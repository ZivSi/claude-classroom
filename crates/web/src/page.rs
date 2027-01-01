//! Everybody in the room, what the mouse does there, and which card is open. The rules are those of the desktop app (`main_window.rs`).

use crate::card::{self, Card, Sent, Themes};
use classroom_core::room_state::{Computer, RoomAct, RoomState};
use classroom_core::time::{self, local, now};
use classroom_core::{Look, NextStep, Offer as RuleOffer, Productive, Rule, Session, SessionStatus, Time, OFFLINE_AFTER, SECOND, SERIOUS_LESSON, SOFA_LESSON};
use classroom_gfx::{Brush, Canvas, Color, PixelRect, Point, Rect, Size, Surface};
use classroom_scene::failure::Offer;
use classroom_scene::figure::FigureTheme;
use classroom_scene::figure_preview::FigurePreview;
use classroom_scene::night;
use classroom_scene::scene_view::{SceneEvent, SceneView};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Durations and the light change without any news.
const REFRESH: i64 = 10 * SECOND;
/// The same for a card that somebody reads. Only with the pictures that come anyway: nothing wakes up for it.
const REFRESH_CARD: i64 = SECOND;
/// So long the helper may still tell how a switch was before the person pressed it.
const ECHO: i64 = 3 * SECOND;
/// The room begins there.
const TOP: f64 = 96.0;
/// Larger pages do not exist.
const MAX_SIZE: u32 = 8192;

/// What the person does on a card.
#[derive(Deserialize)]
#[serde(try_from = "Said")]
pub enum Command {
    Close,
    /// The person has read what the teacher explains.
    EndLesson,
    /// The teacher stands beside the board of the page, which has these words.
    Lesson { name: String },
    /// What the helper found for the motivation boost.
    Cheer { name: String },
    Select { key: String },
    More,
    Open { key: String },
    Dismiss { key: String },
    Return { key: String },
    Remove { key: String },
    Rename { key: String, name: String },
    /// The text of a file on the card, and the way back.
    Doc { path: String },
    /// What was changed in a file.
    Changes { path: String },
    CloseDoc,
    ClearSofa,
    ShowThemes,
    /// Without hours: opens or closes it.
    ShowTimeline { hours: Option<i64> },
    Theme { name: String },
    Notes { on: bool },
    Start { on: bool },
    Serious { on: bool },
    Sofa { on: bool },
    Files { on: bool },
    Watch { on: bool },
    /// The rules of the person.
    ShowRules,
    /// Only the helper has something to do.
    Tell(RoomAct),
    /// The teacher was wrong about this one.
    Fine { key: String },
    Monitoring { on: bool },
    Suggestions { on: bool },
    /// To the next one who needs the person.
    NextStep,
    /// The arrow keys: to the next one at the tables and then on the sofa, or back.
    Step { on: bool },
    /// The answer to this tip has arrived in the chat of its session, or a boost, which answers no tip.
    Answered { key: String, tip: Option<String> },
    /// The person has come back from the pull request of this session.
    Reviewed { key: String },
    WholeRoom,
}

/// A command as the script writes it. Read in this way, it takes far less room in the page than an enum with a tag.
#[derive(Deserialize)]
struct Said {
    r#do: String,
    key: Option<String>,
    name: Option<String>,
    path: Option<String>,
    tip: Option<String>,
    hours: Option<i64>,
    on: Option<bool>,
}

impl TryFrom<Said> for Command {
    type Error = &'static str;

    fn try_from(said: Said) -> Result<Command, &'static str> {
        let Said { r#do, key, name, path, tip, hours, on } = said;
        let key = key.ok_or("no key");
        let name = name.ok_or("no name");
        let on = on.ok_or("on or off?");
        Ok(match &*r#do {
            "close" => Command::Close,
            "endLesson" => Command::EndLesson,
            "lesson" => Command::Lesson { name: name? },
            "cheer" => Command::Cheer { name: name? },
            "select" => Command::Select { key: key? },
            "more" => Command::More,
            "open" => Command::Open { key: key? },
            "dismiss" => Command::Dismiss { key: key? },
            "return" => Command::Return { key: key? },
            "remove" => Command::Remove { key: key? },
            "rename" => Command::Rename { key: key?, name: name? },
            "doc" => Command::Doc { path: path.ok_or("no path")? },
            "changes" => Command::Changes { path: path.ok_or("no path")? },
            "closeDoc" => Command::CloseDoc,
            "clearSofa" => Command::ClearSofa,
            "showThemes" => Command::ShowThemes,
            "showTimeline" => Command::ShowTimeline { hours },
            "theme" => Command::Theme { name: name? },
            "notes" => Command::Notes { on: on? },
            "start" => Command::Start { on: on? },
            "serious" => Command::Serious { on: on? },
            "sofa" => Command::Sofa { on: on? },
            "files" => Command::Files { on: on? },
            "watch" => Command::Watch { on: on? },
            "showRules" => Command::ShowRules,
            "way" => Command::Tell(RoomAct::Way { on: on? }),
            "keep" => Command::Tell(RoomAct::Keep { id: key? }),
            "drop" => Command::Tell(RoomAct::Drop { id: key? }),
            "forget" => Command::Tell(RoomAct::Forget { id: key? }),
            "back" => Command::Tell(RoomAct::Back { id: key? }),
            "gather" => Command::Tell(RoomAct::Gather { key: key? }),
            "notNow" => Command::Tell(RoomAct::NotNow { key: key? }),
            "fine" => Command::Fine { key: key? },
            "monitoring" => Command::Monitoring { on: on? },
            "suggestions" => Command::Suggestions { on: on? },
            "nextStep" => Command::NextStep,
            "step" => Command::Step { on: on? },
            "answered" => Command::Answered { key: key?, tip },
            "reviewed" => Command::Reviewed { key: key? },
            "wholeRoom" => Command::WholeRoom,
            _ => return Err("unknown"),
        })
    }
}

/// For the script. Only what has changed.
#[derive(Default, Serialize)]
struct News {
    #[serde(skip_serializing_if = "Option::is_none")]
    header: Option<Header>,
    /// The card, or null when it was closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<Option<Card>>,
    /// The person wants to know how much got done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cheer: bool,
    /// For the helper.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    acts: Vec<RoomAct>,
}

#[derive(Clone, Default, PartialEq, Serialize)]
struct Header {
    summary: String,
    moved: bool,
    dark: bool,
    /// Around a spotlight, by day.
    dim: bool,
    empty: bool,
    monitoring: bool,
    suggestions: bool,
    /// There is no sofa.
    bare: bool,
    next: NextStep,
    /// How many need the person or were stopped.
    waiting: usize,
    /// The teacher stands in front, and the room behind it is dark.
    lesson: bool,
    /// What the teacher says, for screen readers.
    advice: String,
}

#[derive(Clone, Default, PartialEq)]
enum Shown {
    #[default]
    Nothing,
    /// A session, and one of its agents.
    Session(String, Option<String>),
    Finished,
    Themes,
    Rules,
    /// The last hours, so many.
    Timeline(i64),
}

pub struct Page {
    pub scene: SceneView,
    surface: Surface,
    pixels: Vec<u32>,
    /// The pixels still hold the last picture.
    is_kept: bool,
    areas: Vec<PixelRect>,
    width: u32,
    height: u32,
    scale: f64,
    look: Look,
    /// What the agents do.
    aides: Vec<Session>,
    /// Those on the sofa, and whose chair stays free, while there is no sofa: they are not in `look`.
    resting: (Vec<Arc<Session>>, Vec<Arc<Session>>),
    serious: bool,
    no_sofa: bool,
    shown: Shown,
    /// The path of the file whose text is on the card.
    doc: Option<String>,
    /// What was changed in it is shown, and not its text.
    changes: bool,
    more: bool,
    naming: bool,
    /// Where the header ends.
    head: f64,
    refreshed: Time,
    news: News,
    header: Header,
    card: Option<Card>,
    notes: Option<bool>,
    start: bool,
    /// When the person clicked the last note on the screen that this page has followed.
    looked_at: Time,
    /// It is on its way there: the way from one to the next does not begin with somebody else.
    is_led: bool,
    computers: Vec<Computer>,
    /// The teacher checks on the Claudes, and what came of it.
    watch: (bool, String),
    /// The rules of the person and what was noticed. What came of that, or None while it is off.
    way: (Option<String>, Vec<Rule>, Vec<RuleOffer>, Vec<Rule>, Vec<Rule>),
    /// The cards have a button for changed files.
    files: bool,
    /// The cards say how it goes, and with which steps.
    monitoring: bool,
    /// The boosts too.
    suggests: bool,
    /// Goes from one who needs the person to the next. None: the person goes where they want.
    productive: Option<Productive>,
    /// Who got an answer or a boost here, as they were then: whatever Claude asks or finishes later is new, also with the same words after another prompt.
    answered: HashMap<String, (Arc<Session>, Sent)>,
    /// Whose pull request the person has looked at, and when Claude had finished then: what it pushes later is new to them.
    reviewed: HashMap<String, Option<Time>>,
    /// The switches for monitoring, suggestions, serious mode and no sofa as the helper told them last, and when the person pressed one here.
    told: (bool, bool, bool, bool),
    switched: Time,
    /// The teacher offers to say how much got done.
    offers: bool,
    /// The teacher has explained the sofa.
    knows_sofa: bool,
    /// A mouse button is down in the room.
    is_pressed: bool,
}

/// Its latest prompt and question, and when it has finished.
fn stands(s: &Session) -> (Time, Time, Option<Time>) {
    (s.task_sent_at, s.questions.last().map_or(0, |q| q.at), s.completed_at)
}

fn is_from(s: &Session, day: i64) -> bool {
    s.completed_at.is_some_and(|at| local(at).day_number == day)
}

impl Page {
    pub fn new() -> Page {
        Page {
            scene: SceneView::new(), surface: Surface::new(), pixels: Vec::new(), is_kept: false, areas: Vec::new(), width: 0, height: 0, scale: 1.0,
            look: Look::default(), aides: Vec::new(), resting: Default::default(), serious: false, no_sofa: false, shown: Shown::Nothing, doc: None, changes: false, more: false, naming: false, head: TOP, refreshed: time::MIN,
            news: News::default(), header: Header::default(), card: None, notes: None, start: true, looked_at: time::MIN, is_led: false, computers: Vec::new(), watch: Default::default(), way: Default::default(), files: false, monitoring: false, suggests: true,
            productive: None, answered: Default::default(), reviewed: Default::default(), told: (false, true, false, false), switched: time::MIN, is_pressed: false, offers: false, knows_sofa: false,
        }
    }

    pub fn set_state(&mut self, json: &[u8]) -> bool {
        let Ok(mut state) = serde_json::from_slice::<RoomState>(json) else { return false };
        let now = now();
        self.computers = std::mem::take(&mut state.computers);
        let is_away = |s: &Session| self.computers.iter().any(|c| c.away && s.t3_environment.as_ref() == Some(&c.id));
        // An agent is on the computer of its Claude.
        let far: HashSet<&str> = state.tables.iter().filter(|s| is_away(s)).flat_map(|s| s.agents.iter().map(|a| &*a.id)).collect();
        state.aides.iter_mut().for_each(|s| s.cut_off = far.contains(s.key()).then(|| s.last_heard()));
        let mut seen = HashSet::new();
        for all in [&mut state.tables, &mut state.sofa, &mut state.helpers] {
            all.retain(|s| !s.session_id.is_empty() && seen.insert(s.session_id.clone()));
            for s in all {
                s.cut_off = is_away(s).then(|| s.last_heard());
                // The helper listens to heartbeats and says when somebody is lost. Without news, everybody is as well as before.
                if s.last_beat.is_some() && s.gone_since(now).is_none() {
                    s.last_beat = Some(time::MAX);
                }
            }
        }
        self.look = state.look();
        self.aides = std::mem::take(&mut state.aides);
        self.resting = Default::default();
        self.told = (state.monitoring, !state.no_suggestions, state.serious, state.no_sofa);
        self.follow_told(now);
        // The same words after another prompt are a new wish.
        let mut answered = std::mem::take(&mut self.answered);
        answered.retain(|key, (old, _)| self.find(key).is_some_and(|s| stands(s) == stands(old) && s.tip == old.tip));
        self.answered = answered;
        let mut reviewed = std::mem::take(&mut self.reviewed);
        reviewed.retain(|key, done| self.find(key).is_some_and(|s| s.completed_at == *done));
        self.reviewed = reviewed;
        self.scene.table_order = state.order;
        self.notes = state.notes;
        self.start = !state.no_start;
        self.watch = (state.watch, state.watched);
        self.files = state.changed_files;
        // Without an id, nobody could do anything about it.
        state.way.retain(|r| !r.id.is_empty());
        state.offers.retain(|o| !o.rule.id.is_empty());
        self.way = if state.knows_way { (Some(state.way_says), state.way, state.offers, state.never, state.agenda) } else { Default::default() };
        self.knows_sofa |= state.knows_sofa;
        let theme = FigureTheme::parse(&state.theme).unwrap_or_default();
        if theme != self.scene.characters() {
            self.scene.set_characters(theme);
        }
        match state.look_at.filter(|to| to.at != self.looked_at) {
            Some(to) => {
                self.looked_at = to.at;
                // Whoever has left meanwhile leaves everything as it is.
                if self.find(&to.key).is_some() {
                    self.is_led = true;
                    self.select(Shown::Session(to.key, None));
                    self.is_led = false;
                } else {
                    self.refresh();
                }
            }
            None => self.refresh(),
        }
        true
    }

    /// The helper has been silent for too long, so nobody here is still known to work. The next news end that.
    pub fn offline(&mut self) {
        let at = now() - OFFLINE_AFTER;
        for s in self.look.tables.iter_mut().chain(&mut self.look.helpers) {
            Arc::make_mut(s).cut_off.get_or_insert(at);
        }
        for s in &mut self.aides {
            s.cut_off.get_or_insert(at);
        }
        self.refresh();
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f64) {
        let scale = if scale.is_finite() { scale.clamp(0.25, 8.0) } else { 1.0 };
        (self.width, self.height, self.scale) = (width.min(MAX_SIZE), height.min(MAX_SIZE), scale);
        let count = self.width as usize * self.height as usize;
        // Never two at once, and not a new one for every step while somebody drags the edge of the window: WebAssembly gives no memory back.
        if count > self.pixels.capacity() || count < self.pixels.capacity() / 2 {
            self.pixels = Vec::new();
            self.pixels.reserve_exact(count + count / 8);
        }
        self.pixels.clear();
        self.pixels.resize(count, 0);
        self.is_kept = false;
        self.scene.resize(self.size(), scale);
    }

    fn size(&self) -> Size {
        Size::new(self.width as f64 / self.scale, self.height as f64 / self.scale)
    }

    pub fn set_covered(&mut self, right: f64, bottom: f64, top: f64) {
        let edge = |covered: f64| if covered > 24.0 { covered } else { 24.0 };
        self.head = if top > TOP { top.min(1000.0) } else { TOP };
        self.scene.set_insets(24.0, self.head, edge(right), edge(bottom));
    }

    pub fn draw(&mut self) -> f64 {
        self.areas.clear();
        if self.pixels.is_empty() {
            return REFRESH as f64;
        }
        let now = now();
        let patience = if matches!(self.shown, Shown::Session(..)) { REFRESH_CARD } else { REFRESH };
        if !(0..patience).contains(&(now - self.refreshed)) || !self.waits_for_echo(now) && self.told != (self.monitoring, self.suggests, self.serious, self.no_sofa) {
            self.refresh();
        }
        let size = self.size();
        let c = self.surface.begin(self.width, self.height, self.scale);
        self.scene.draw(c);
        // Keeps the header readable when the room is moved behind it.
        let floor = night::floor();
        // The teacher begins right below.
        let end = if self.scene.teacher_areas()[0].w > 0.0 { TOP } else { 104.0 }.max(self.head);
        let stops = [(0.0, floor), (0.72, floor.with_alpha(0xF4)), (1.0, floor.with_alpha(0))];
        if self.scene.lesson().is_none() {
            c.fill_rect(Brush::linear(&stops, Point::new(0.0, 0.0), Point::new(0.0, 1.0)), Rect::new(0.0, 0.0, size.w, end));
        }
        self.areas = self.surface.finish(&mut self.pixels, self.is_kept);
        self.is_kept = true;
        // The view only starts to glide with a picture, and then "Whole room" has something to do.
        self.update_moved();
        self.scene.next_frame().map_or(REFRESH as f64, |wait| wait.as_secs_f64() * 1000.0)
    }

    pub fn is_stale(&self) -> bool {
        !self.is_kept || self.scene.needs_draw()
    }
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    pub fn areas(&self) -> &[PixelRect] {
        &self.areas
    }

    fn find(&self, key: &str) -> Option<&Arc<Session>> {
        self.look.tables.iter().chain(&self.look.sofa).chain(&self.look.helpers).find(|s| s.key() == key)
    }

    /// Brings the room and the card up to date.
    fn refresh(&mut self) {
        let now = now();
        self.refreshed = now;
        self.follow_told(now);
        self.turn_productive(now);
        if let Some(mode) = &mut self.productive {
            mode.no_boosts = !self.suggests;
            mode.reviewed = self.reviewed.keys().cloned().collect();
            mode.answered = self.answered.iter().filter(|(_, a)| a.1 == Sent::Answer).map(|(key, _)| key.clone()).collect();
            mode.answers(|key, _| self.answered.contains_key(key));
        }
        self.scene.update_light();
        self.scene.set_sessions(&self.look.tables, &self.look.sofa, &self.look.kept);
        let stopped = self.look.tables.iter().filter(|s| s.status_at(now) == SessionStatus::Failed);
        self.scene.set_offers(stopped.map(|s| (s.key().to_owned(), offer(s))).collect());
        // Its card must not open again by itself if it returns.
        let is_here = match &self.shown {
            // An agent that is done merges into its session. Whoever looks at its card can read what it has reported, until the session forgets it. A file that somebody reads stays.
            Shown::Session(key, Some(id)) if self.doc.is_none() => self.find(key).is_some_and(|s| s.agents.iter().any(|a| a.id == *id)),
            Shown::Session(key, _) => self.find(key).is_some(),
            Shown::Finished => !self.look.sofa.is_empty(),
            Shown::Rules => self.way.0.is_some(),
            Shown::Nothing | Shown::Themes | Shown::Timeline(_) => true,
        };
        if !is_here {
            // The person stays with the session when only its agent is done.
            let leader = match &self.shown {
                Shown::Session(key, Some(_)) if self.productive.is_some() && self.find(key).is_some() => Some(key.clone()),
                _ => None,
            };
            self.show(leader.map_or(Shown::Nothing, |key| Shown::Session(key, None)));
        }
        self.scene.set_has_teacher(self.productive.is_some());
        self.be_productive(now);
        self.update_header(now);
        self.update_card(now);
    }

    fn waits_for_echo(&self, now: Time) -> bool {
        (0..ECHO).contains(&now.saturating_sub(self.switched))
    }

    /// The switches are as the helper says, except right after the person pressed one here.
    fn follow_told(&mut self, now: Time) {
        let (mut serious, mut no_sofa) = (self.serious, self.no_sofa);
        if !self.waits_for_echo(now) {
            (self.monitoring, self.suggests, serious, no_sofa) = self.told;
        }
        self.set_mood(serious, no_sofa);
    }

    /// Serious mode has no sofa either.
    fn is_bare(&self) -> bool {
        self.serious || self.no_sofa
    }

    /// Without a sofa, whoever rests is not in the room at all.
    fn set_mood(&mut self, serious: bool, no_sofa: bool) {
        let was_bare = self.is_bare();
        if (serious, no_sofa) != (self.serious, self.no_sofa) {
            (self.serious, self.scene.serious) = (serious, serious);
            (self.no_sofa, self.scene.no_sofa) = (no_sofa, no_sofa);
            self.is_kept = false; // A new picture at once, although nobody may have moved.
            if was_bare != self.is_bare() && self.scene.lesson().is_some_and(|words| words == SOFA_LESSON || words == SERIOUS_LESSON) {
                self.scene.end_lesson(); // It has the words of the other mode.
            }
        }
        let on = self.is_bare();
        let Look { sofa, kept, .. } = &mut self.look;
        if on && !sofa.is_empty() {
            self.resting = (std::mem::take(sofa), std::mem::take(kept));
        } else if !on && !self.resting.0.is_empty() {
            (*sofa, *kept) = std::mem::take(&mut self.resting);
        }
    }

    /// With advanced monitoring comes the way from one to the next.
    fn turn_productive(&mut self, now: Time) {
        if !self.monitoring {
            self.productive = None;
        } else if self.productive.is_none() {
            // It goes to whoever needs the person most, whoever is on the card now. Not while the person reads or writes there.
            let mut mode = Productive::new(!self.suggests);
            for session in self.look.tables.iter().filter(|s| self.answered.contains_key(s.key())) {
                mode.left(session, true);
            }
            let is_wanted = mode.next(&self.look.tables, now).is_some();
            if is_wanted && !self.is_led && matches!(self.shown, Shown::Session(..)) && self.doc.is_none() && !self.naming {
                self.show(Shown::Nothing);
            } else if matches!(self.shown, Shown::Session(..)) {
                mode.stay(); // It does not jump later, when that one leaves.
            }
            self.productive = Some(mode);
        }
    }

    /// With advanced monitoring: goes to whoever needs the person most, at the start and with each "Next step", and has the teacher say what
    /// would help.
    fn be_productive(&mut self, now: Time) {
        if self.shown == Shown::Nothing && !self.is_pressed {
            if let Some(key) = self.productive.as_mut().and_then(|p| p.go(&self.look.tables, now)) {
                self.show(Shown::Session(key, None));
            }
        }
        let invites = self.next_step(now) == NextStep::Go;
        let shown = if let Shown::Session(key, _) = &self.shown { self.find(key) } else { None };
        // In an empty room, there is something else to read.
        let is_empty = self.look.tables.is_empty() && self.look.sofa.is_empty();
        let is_sent = shown.is_some_and(|s| self.answered.contains_key(s.key()));
        self.offers = !is_empty && !is_sent && self.productive.as_ref().is_some_and(|p| p.offers(shown.map(|s| &**s), &self.look.tables, now));
        self.scene.teacher_leads = invites || self.offers;
        let Some(mode) = &self.productive else {
            self.scene.teacher = None;
            return;
        };
        let words = match &self.shown {
            _ if self.offers => Some(Productive::OFFER.to_owned()),
            Shown::Session(key, _) => {
                let words = |s: &Arc<Session>| match self.answered.contains_key(s.key()) {
                    _ if invites => Productive::GO_ON.to_owned(),
                    // It has the message, but nothing has changed yet.
                    true if !matches!(s.status_at(now), SessionStatus::Failed | SessionStatus::Quiet) => Productive::SENT.to_owned(),
                    _ => mode.advice(s, now),
                };
                self.find(key).map(words)
            }
            _ => Some(mode.nobody(&self.look.tables, now).to_owned()),
        };
        self.scene.teacher = words;
    }

    /// Whether it is time for the next step.
    fn next_step(&self, now: Time) -> NextStep {
        let Some(mode) = &self.productive else { return NextStep::Nobody };
        let is_answered = |s: &Session| self.answered.contains_key(s.key());
        match &self.shown {
            Shown::Session(key, _) => self.find(key).map_or(NextStep::Nobody, |s| mode.next_step(Some(s), is_answered(s), &self.look.tables, now)),
            _ => mode.next_step(None, false, &self.look.tables, now),
        }
    }

    /// Who has finished today and is still at the table. Somebody who finished yesterday can sit there too.
    fn sitting_today(&self, now: Time) -> impl Iterator<Item = &Arc<Session>> {
        let today = local(now).day_number;
        self.look.tables.iter().filter(move |s| s.status_at(now) == SessionStatus::Finished && is_from(s, today))
    }

    fn update_header(&mut self, now: Time) {
        let look = &self.look;
        let count = |status| look.tables.iter().filter(|s| s.status_at(now) == status).count();
        let today = local(now).day_number;
        let finished = self.sitting_today(now).count() + look.sofa.iter().chain(&self.resting.0).filter(|s| is_from(s, today)).count();
        let counts = [(count(SessionStatus::Working), "working"), (count(SessionStatus::NeedsYou), "waiting for you"), (count(SessionStatus::Failed), "stopped"), (finished, "finished today")];
        let summary: Vec<String> = counts.iter().filter(|c| c.0 > 0).map(|(n, what)| format!("{n} {what}")).collect();
        let empty = look.tables.is_empty() && look.sofa.is_empty();
        let next = self.next_step(now);
        let header = Header {
            summary: summary.join("  ·  "), moved: self.scene.is_moved(), dark: night::is_dark(), dim: night::is_dim(), empty,
            monitoring: self.monitoring, suggestions: self.suggests, bare: self.is_bare(), next, waiting: counts[1].0 + counts[2].0, lesson: self.scene.lesson().is_some(), advice: self.scene.lesson().or(self.scene.teacher.as_deref()).unwrap_or_default().to_owned(),
        };
        if header != self.header {
            self.header.clone_from(&header);
            self.news.header = Some(header);
        }
    }

    fn update_moved(&mut self) {
        if self.scene.is_moved() != self.header.moved {
            self.header.moved = !self.header.moved;
            self.news.header = Some(self.header.clone());
        }
    }

    fn update_card(&mut self, now: Time) {
        let card = match &self.shown {
            Shown::Nothing => None,
            Shown::Finished => Some(card::finished(&self.look.sofa, self.sitting_today(now), now)),
            Shown::Timeline(hours) => Some(Card::Timeline { hours: *hours }),
            Shown::Themes => Some(Card::Themes(Themes { chosen: self.scene.characters().name(), all: FigureTheme::ALL.map(FigureTheme::name), notes: self.notes, start: self.start, serious: self.serious, sofa: !self.no_sofa, suggestions: self.suggests, files: self.files, watch: self.watch.0, watched: self.watch.1.clone(), way: self.way.0.clone(), computers: self.computers.clone() })),
            Shown::Rules => self.way.0.as_ref().map(|says| self.rules(says, now)),
            Shown::Session(key, agent) => self.find(key).map(|s| {
                let agent = agent.as_ref().and_then(|id| s.agents.iter().find(|a| a.id == *id));
                let rests = self.look.sofa.iter().any(|r| r.key() == s.key());
                let sent = self.answered.get(s.key()).map(|a| a.1);
                let on = card::Switches { monitoring: self.monitoring, suggests: self.suggests, watches: self.watch.0, is_bare: self.is_bare(), files: self.files };
                let nobody = Session::default();
                let who = agent.map_or(&**s, |a| self.aides.iter().find(|s| s.session_id == a.id).unwrap_or(&nobody));
                let card = card::session(who, rests, self.naming, self.more, on, now);
                // An agent is as silent as its session.
                let last = if rests || agent.is_some_and(|a| a.done) { None } else { [who, &**s].into_iter().find_map(|s| card::last_news(s, now)) };
                let card = match agent {
                    Some(agent) => card.of_agent(s, agent, who, now),
                    None if self.way.0.is_some() => card.sent(sent).your_way(s, &self.way.1, &self.way.2, rests, now),
                    None => card.sent(sent),
                }.heard(last);
                match &self.doc {
                    Some(path) => card::doc(s, path, self.changes, card),
                    None => Card::Session(Box::new(card)),
                }
            }),
        };
        if card != self.card {
            self.card.clone_from(&card);
            self.news.card = Some(card);
        }
    }

    fn rules(&self, says: &str, now: Time) -> Card {
        let is_here = |s: &&Arc<Session>| !self.computers.iter().any(|c| s.t3_environment.as_ref() == Some(&c.id));
        let mut folders = Vec::new();
        let mut projects = Vec::new();
        for s in self.look.tables.iter().chain(&self.look.sofa).chain(&self.resting.0).filter(is_here) {
            let name = card::project(&s.folder);
            if !name.is_empty() && !folders.contains(&&*s.folder) && folders.len() < 12 {
                folders.push(&*s.folder);
                projects.push((s.key().to_owned(), name.to_owned()));
            }
        }
        let (_, all, offers, never, agenda) = &self.way;
        let lines = |some: &[Rule]| some.iter().filter(|r| !r.id.is_empty()).map(|r| card::rule(r, Some(now))).collect();
        Card::Rules(card::Rules { offers: offers.iter().map(|o| card::offer(o, all)).collect(), all: all.iter().map(|r| card::rule(r, Some(now))).collect(), never: lines(never), agenda: lines(agenda), says: says.to_owned(), projects })
    }

    fn show(&mut self, shown: Shown) {
        // An agent that is a session of its own has a card of its own.
        let shown = match shown {
            Shown::Session(_, Some(id)) if self.look.helpers.iter().any(|s| s.key() == id) => Shown::Session(id, None),
            other => other,
        };
        if let Shown::Session(old, _) = &self.shown {
            let is_left = !matches!(&shown, Shown::Session(new, _) if new == old);
            if let (true, Some(old)) = (is_left, self.find(old).cloned()) {
                if let Some(productive) = &mut self.productive {
                    productive.left(&old, self.answered.contains_key(old.key()));
                }
            }
        }
        (self.doc, self.more, self.naming) = (None, false, false);
        self.scene.selected_key = if let Shown::Session(key, _) = &shown { Some(key.clone()) } else { None };
        self.shown = shown;
    }

    /// Opens a card, or none.
    fn select(&mut self, shown: Shown) {
        self.productive.iter_mut().for_each(Productive::stay);
        self.show(shown);
        self.refresh();
    }

    /// Shows the chat, also if this page stands in front of it.
    fn open(&mut self, session: &Session) {
        // The page itself never follows a t3code:// link: T3 Code would ask about it every time.
        if session.t3_link().is_some() {
            let key = session.key();
            self.news.acts.extend([RoomAct::Open { key: key.to_owned() }, RoomAct::Uncover { key: key.to_owned() }]);
        }
    }

    pub fn moved(&mut self, at: Point) {
        self.scene.pointer_moved(at);
        self.update_moved();
    }

    pub fn wheel(&mut self, at: Point, by: f64) {
        if by.is_finite() {
            self.scene.wheel(at, by.clamp(-20.0, 20.0));
            self.update_moved();
        }
    }

    pub fn pressed(&mut self, at: Point, right: bool, ctrl: bool) {
        self.is_pressed = true;
        self.scene.pointer_pressed(at, right, ctrl);
    }

    pub fn lost(&mut self) {
        self.is_pressed = false;
        self.scene.capture_lost();
    }

    pub fn released(&mut self, at: Point, right: bool) {
        self.is_pressed = false;
        let event = self.scene.pointer_released(at, right);
        self.update_moved();
        let Some(event) = event else { return };
        match event {
            SceneEvent::RemoveClicked(session) => {
                let key = session.key().to_owned();
                if session.waits_to_be_seen() {
                    self.explain_sofa(&key);
                }
                let act = if session.waits_to_be_seen() { RoomAct::Dismiss { key: key.clone() } } else { RoomAct::Remove { key: key.clone() } };
                self.news.acts.push(act);
                if matches!(&self.shown, Shown::Session(shown, _) if *shown == key) {
                    if session.waits_to_be_seen() { self.go_on_from(&key) } else { self.select(Shown::Nothing) }
                }
            }
            SceneEvent::TeacherClicked => self.follow_teacher(),
            SceneEvent::SofaClicked => self.select(if self.look.sofa.is_empty() { Shown::Nothing } else { Shown::Finished }),
            SceneEvent::OfferClicked(session) => self.open(&session),
            SceneEvent::RenameClicked(session, agent) => {
                // An agent inside of a session is gone in a moment, so the name is for the session.
                let agent = agent.filter(|id| self.look.helpers.iter().any(|s| s.key() == id));
                self.show(Shown::Session(session.key().to_owned(), agent));
                self.naming = true;
                self.refresh();
            }
            SceneEvent::SessionClicked(None, _) => self.select(Shown::Nothing),
            SceneEvent::SessionClicked(Some(session), agent) => self.select(Shown::Session(session.key().to_owned(), agent)),
        }
    }

    /// The first time, the teacher says what that does to its chat.
    fn explain_sofa(&mut self, key: &str) {
        if !self.knows_sofa && self.find(key).is_some_and(|s| s.t3_link().is_some()) {
            self.knows_sofa = true;
            self.scene.teach(if self.is_bare() { SERIOUS_LESSON } else { SOFA_LESSON });
            self.refresh();
        }
    }

    /// A click on the teacher.
    fn follow_teacher(&mut self) {
        if self.offers { self.news.cheer = true } else { self.go_on() }
    }

    /// To the next one who needs the person.
    fn go_on(&mut self) {
        if self.next_step(now()) != NextStep::Go {
            return;
        }
        let from = if let Shown::Session(key, _) = &self.shown { key.clone() } else { String::new() };
        self.go_on_from(&from);
    }

    /// To the neighbour of the one in view. The same as a click.
    fn go_along(&mut self, forward: bool) {
        let mut from = if let Shown::Session(key, _) = &self.shown { &**key } else { "" };
        // An agent with a card of its own sits with its session.
        if let Some(leader) = self.look.tables.iter().find(|s| s.agents.iter().any(|a| a.id == from)) {
            from = leader.key();
        }
        if let Some(key) = self.scene.neighbour(from, &self.look.sofa, forward) {
            self.select(Shown::Session(key, None));
        }
    }

    /// Whoever goes to the sofa is done, so that does the same as "Next step". Without a next one, the card only closes.
    fn go_on_from(&mut self, key: &str) {
        self.show(Shown::Nothing);
        if let Some(mode) = &mut self.productive {
            mode.step(key);
        }
        self.refresh();
    }

    pub fn command(&mut self, json: &[u8]) {
        let Ok(command) = serde_json::from_slice(json) else { return };
        match command {
            Command::Close => self.select(Shown::Nothing),
            Command::EndLesson => drop(self.scene.end_lesson()),
            Command::Lesson { name } => {
                self.scene.teach_beside(&classroom_core::text::clean(&name, 200));
                self.refresh();
            }
            Command::Cheer { name } => {
                self.scene.teach(&classroom_core::text::clean(&name, 200));
                self.refresh();
            }
            Command::Select { key } => self.select(Shown::Session(key, None)),
            Command::More => {
                self.more = !self.more;
                self.refresh();
            }
            Command::Open { key } => {
                if let Some(session) = self.find(&key).cloned() {
                    self.open(&session);
                }
            }
            Command::Dismiss { key } => {
                self.explain_sofa(&key);
                self.news.acts.push(RoomAct::Dismiss { key: key.clone() });
                self.go_on_from(&key);
            }
            // Its card stays, and says where it is as soon as the helper tells.
            Command::Return { key } => self.news.acts.push(RoomAct::Return { key }),
            Command::Remove { key } => {
                self.news.acts.push(RoomAct::Remove { key });
                self.select(Shown::Nothing);
            }
            Command::Rename { key, name } => {
                self.news.acts.push(RoomAct::Rename { key, name });
                self.naming = false;
                self.refresh();
            }
            Command::Doc { path } => {
                let is_there = matches!(&self.shown, Shown::Session(key, _) if self.find(key).is_some_and(|s| s.docs.iter().any(|d| d.path == path)));
                if is_there {
                    (self.doc, self.changes) = (Some(path), false);
                    self.refresh();
                }
            }
            Command::Changes { path } => {
                let is_there = matches!(&self.shown, Shown::Session(key, None) if self.find(key).is_some_and(|s| s.trail.edits_of(&path).is_some()));
                if is_there && self.files {
                    (self.doc, self.changes) = (Some(path), true);
                    self.refresh();
                }
            }
            Command::CloseDoc => {
                self.doc = None;
                self.refresh();
            }
            Command::ClearSofa => {
                self.news.acts.push(RoomAct::ClearSofa);
                self.select(Shown::Nothing);
            }
            Command::ShowThemes => self.select(if self.shown == Shown::Themes { Shown::Nothing } else { Shown::Themes }),
            Command::ShowTimeline { hours } => self.select(match hours {
                None if matches!(self.shown, Shown::Timeline(_)) => Shown::Nothing,
                hours => Shown::Timeline(hours.unwrap_or(4)),
            }),
            Command::Theme { name } => self.news.acts.push(RoomAct::Theme { name }),
            Command::Notes { on } => self.news.acts.push(RoomAct::Notes { on }),
            Command::Start { on } => self.news.acts.push(RoomAct::Start { on }),
            Command::Watch { on } => self.news.acts.push(RoomAct::Watch { on }),
            Command::Files { on } => self.news.acts.push(RoomAct::Files { on }),
            Command::ShowRules => self.select(Shown::Rules),
            Command::Tell(act) => self.news.acts.push(act),
            Command::Fine { key } => self.news.acts.push(RoomAct::Fine { key }),
            Command::Serious { on } => {
                self.switched = now();
                self.set_mood(on, self.no_sofa);
                self.news.acts.push(RoomAct::Serious { on });
                self.refresh();
            }
            Command::Sofa { on } => {
                self.switched = now();
                self.set_mood(self.serious, !on);
                self.news.acts.push(RoomAct::Sofa { on });
                self.refresh();
            }
            Command::Monitoring { on } => {
                (self.monitoring, self.switched) = (on, now());
                // It takes the person to whoever needs them most, also from the timeline.
                if on && !matches!(self.shown, Shown::Session(..)) {
                    self.show(Shown::Nothing);
                }
                self.news.acts.push(RoomAct::Monitoring { on });
                self.refresh();
            }
            Command::Suggestions { on } => {
                (self.suggests, self.switched) = (on, now());
                self.news.acts.push(RoomAct::Suggestions { on });
                self.refresh();
            }
            Command::Answered { key, tip } => {
                let sent = if tip.is_some() { Sent::Answer } else { Sent::Boost };
                // A card without the tip, such as "nothing, I'm good", can still have a question.
                let is_it = |s: &&Arc<Session>| tip.as_ref().is_none_or(|tip| s.tip == *tip || tip.is_empty() && s.waits_for_reply());
                if let Some(s) = self.find(&key).filter(is_it) {
                    let about = (s.clone(), sent);
                    if tip.is_some_and(|tip| !tip.is_empty()) {
                        // The helper remembers it for a page that is opened later.
                        self.news.acts.push(RoomAct::Heard { key: key.clone(), tip: s.tip.clone() });
                    }
                    self.answered.insert(key, about);
                    self.refresh();
                }
            }
            Command::Reviewed { key } => {
                if let Some(done) = self.find(&key).map(|s| s.completed_at) {
                    self.reviewed.insert(key, done);
                    self.refresh();
                }
            }
            Command::NextStep => self.go_on(),
            Command::Step { on } => self.go_along(on),
            Command::WholeRoom => {
                self.scene.show_all();
                self.update_moved();
            }
        }
    }

    /// The face that a session has in this room, on white.
    pub fn face(&self, key: &[u8], width: u32, scale: f64) -> Vec<u32> {
        let key = String::from_utf8_lossy(key);
        picture(width, width, scale, Color::WHITE, |c| FigurePreview::of(self.scene.characters(), &key).draw_face(c))
    }

    pub fn take(&mut self) -> String {
        let news = std::mem::take(&mut self.news);
        if news.header.is_none() && news.card.is_none() && news.acts.is_empty() && !news.cheer {
            return String::new();
        }
        serde_json::to_string(&news).unwrap_or_default()
    }
}

/// What can be done from here for a session that an error stopped.
fn offer(session: &Session) -> Offer {
    if session.t3_link().is_some() {
        Offer { hint: String::new(), button: "Open in T3 Code" }
    } else {
        Offer { hint: card::go_on(session), button: "" }
    }
}

pub fn preview(theme: usize, width: u32, height: u32, scale: f64) -> Vec<u32> {
    picture(width, height, scale, Color::hex("#E3F1FD"), |c| {
        if let Some(theme) = FigureTheme::ALL.get(theme) {
            FigurePreview::new(*theme).draw(c);
        }
    })
}

fn picture(width: u32, height: u32, scale: f64, ground: Color, draw: impl FnOnce(&mut Canvas)) -> Vec<u32> {
    let (width, height) = (width.min(1000), height.min(1000));
    let mut pixels = vec![0; width as usize * height as usize];
    let mut surface = Surface::new();
    let c = surface.begin(width, height, scale);
    c.fill_rect(ground, Rect::new(0.0, 0.0, FigurePreview::WIDTH + 1.0, FigurePreview::HEIGHT + 1.0));
    draw(c);
    surface.finish(&mut pixels, false);
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::MINUTE;
    use serde_json::{json, Value};

    fn iso(at: Time) -> String {
        time::format(at)
    }

    fn page(state: &Value) -> Page {
        let mut page = Page::new();
        page.resize(700, 900, 1.0);
        assert!(page.set_state(state.to_string().as_bytes()));
        page.draw();
        page
    }

    fn said(page: &mut Page) -> Value {
        serde_json::from_str(&page.take()).unwrap_or(Value::Null)
    }

    fn click_on(page: &mut Page, key: &str, right: bool) {
        for y in (80..900).step_by(12) {
            for x in (0..700).step_by(12) {
                let at = Point::new(x as f64, y as f64);
                page.scene.pointer_pressed(at, right, false);
                page.released(at, right);
                if matches!(&page.shown, Shown::Session(shown, _) if shown == key) {
                    return;
                }
                page.take();
            }
        }
        panic!("nobody there");
    }

    #[test]
    fn who_finished_yesterday_did_not_finish_today() {
        for (ago, said_so) in [(0, "1 finished today"), (24 * 60 * MINUTE, "")] {
            let at = iso(now() - ago);
            let state = json!({ "tables": [{ "sessionId": "a", "folder": "/code/blog", "status": "Finished", "completedAt": at, "firstSeen": at, "lastSeen": at, "lastSentAt": at }] });
            assert_eq!(said_so, page(&state).header.summary);
        }
    }

    #[test]
    fn a_finished_one_is_named_and_sent_to_the_sofa() {
        let at = iso(now());
        let state = json!({ "tables": [{ "sessionId": "a", "folder": "/code/blog", "status": 3, "completedAt": at, "firstSeen": at, "lastSeen": at, "lastSentAt": at }] });
        let mut state = state;
        state["tables"][0]["status"] = serde_json::to_value(SessionStatus::Finished).unwrap();
        let mut page = page(&state);
        assert_eq!("1 finished today", said(&mut page)["header"]["summary"]);
        click_on(&mut page, "a", true);
        let card = said(&mut page)["card"].clone();
        assert_eq!((json!("session"), json!("blog"), json!(true)), (card["kind"].clone(), card["name"].clone(), card["naming"].clone()));
        assert_eq!("Send to sofa", card["leave"]);
        page.command(br#"{"do":"notes","on":false}"#);
        assert_eq!(json!([{ "act": "notes", "on": false }]), said(&mut page)["acts"]);
        page.command(br#"{"do":"start","on":false}"#);
        assert_eq!(json!([{ "act": "start", "on": false }]), said(&mut page)["acts"]);
        page.command(br#"{"do":"rename","key":"a","name":"Rosie"}"#);
        assert_eq!(json!([{ "act": "rename", "key": "a", "name": "Rosie" }]), said(&mut page)["acts"]);
        state["names"] = json!({ "a": "Rosie" });
        assert!(page.set_state(state.to_string().as_bytes()));
        assert_eq!("Rosie", said(&mut page)["card"]["name"]);
        page.command(br#"{"do":"dismiss","key":"a"}"#);
        let news = said(&mut page);
        assert_eq!((json!([{ "act": "dismiss", "key": "a" }]), Value::Null), (news["acts"].clone(), news["card"].clone()));
        assert!(news.as_object().unwrap().contains_key("card"), "null closes the card");
    }

    #[test]
    fn the_arrow_keys_go_around_the_tables_and_then_to_the_sofa() {
        let at = |n: i64| iso(now() - n * MINUTE);
        let one = |id: &str, account: &str, status: &str, n: i64| {
            json!({ "sessionId": id, "accountId": account, "folder": "/code/x", "status": status, "firstSeen": at(n), "lastSeen": at(0), "lastSentAt": at(0),
                "completedAt": if status == "Finished" { json!(at(n)) } else { Value::Null } })
        };
        let mut tables: Vec<Value> = ["a", "b", "c", "d", "e"].iter().zip([50, 40, 30, 20, 10]).map(|(id, n)| one(id, "me", "Working", n)).collect();
        tables.push(one("z", "work", "Working", 5));
        let state = json!({ "tables": tables, "order": ["work", "me"], "sofa": [one("s", "me", "Finished", 1), one("t", "me", "Finished", 9)] });
        let mut page = page(&state);
        let walk = |page: &mut Page, on: bool, times: usize| -> String {
            let mut keys = String::new();
            for _ in 0..times {
                page.command(json!({ "do": "step", "on": on }).to_string().as_bytes());
                let Shown::Session(key, None) = &page.shown else { panic!("nobody") };
                assert_eq!(Some(key), page.scene.selected_key.as_ref());
                keys += key;
            }
            keys
        };
        // The first table first. Its seats alternate between the sides, and the way goes along one side and back along the other.
        assert_eq!("zacedbstza", walk(&mut page, true, 10));
        assert_eq!("ztsbdecazt", walk(&mut page, false, 10));
        for (on, first) in [(true, "z"), (false, "t")] {
            page.command(br#"{"do":"close"}"#);
            assert_eq!(first, walk(&mut page, on, 1), "with nobody in view");
        }
        // Also with the spotlight, and not from one who has left.
        page.command(br#"{"do":"monitoring","on":true}"#);
        assert_eq!("zac", walk(&mut page, true, 3));
        assert!(page.scene.teacher.is_some());
        assert!(page.set_state(json!({ "tables": [one("a", "me", "Working", 5)] }).to_string().as_bytes()));
        assert_eq!("aa", walk(&mut page, true, 2));
        let mut empty = Page::new();
        empty.command(br#"{"do":"step","on":true}"#);
        assert!(empty.shown == Shown::Nothing);
    }

    #[test]
    fn serious_mode_has_no_sofa_and_brings_it_back() {
        let at = iso(now());
        let one = |id: &str, status: &str| json!({ "sessionId": id, "accountId": "me", "status": status, "firstSeen": at, "lastSeen": at, "lastSentAt": at, "completedAt": at, "t3Environment": "e", "t3Thread": id });
        let state = |serious: Value, tables: Value, sofa: Value| json!({ "serious": serious, "tables": tables, "sofa": sofa, "kept": ["s"] }).to_string();
        let (a, b, s) = (one("a", "Finished"), one("b", "NeedsYou"), one("s", "Finished"));
        let all = |serious: bool| state(json!(serious), json!([a, b]), json!([s]));
        // From the first picture on.
        let mut page = Page::new();
        page.resize(700, 900, 1.0);
        assert!(page.set_state(all(true).as_bytes()));
        assert!(page.scene.serious && page.look.sofa.is_empty() && page.look.kept.is_empty());
        page.draw();
        assert_eq!((json!(true), json!("1 waiting for you  ·  2 finished today")), { let h = &said(&mut page)["header"]; (h["bare"].clone(), h["summary"].clone()) });
        // The arrow keys and a click on an old list lead to nobody who rests.
        for _ in 0..6 {
            page.command(br#"{"do":"step","on":true}"#);
            assert!(matches!(&page.shown, Shown::Session(key, _) if key != "s"));
        }
        page.command(br#"{"do":"select","key":"s"}"#);
        assert!(page.shown == Shown::Nothing);
        // The same button with another name, and the words of the teacher the first time.
        page.command(br#"{"do":"select","key":"a"}"#);
        let card = said(&mut page)["card"].clone();
        assert_eq!((json!("Remove Claude"), json!(true)), (card["leave"].clone(), card["toSofa"].clone()));
        page.command(br#"{"do":"dismiss","key":"a"}"#);
        let news = said(&mut page);
        assert_eq!((json!([{ "act": "dismiss", "key": "a" }]), json!(SERIOUS_LESSON), Value::Null), (news["acts"].clone(), news["header"]["advice"].clone(), news["card"].clone()));
        assert!(page.set_state(state(json!(true), json!([b]), json!([a, s])).as_bytes()));
        assert!(page.find("a").is_none());
        // Its thread was brought back.
        assert!(page.set_state(all(true).as_bytes()));
        assert!(page.find("a").is_some());
        page.command(br#"{"do":"endLesson"}"#);
        page.command(br#"{"do":"dismiss","key":"a"}"#);
        assert!(page.scene.lesson().is_none(), "only the first time");
        // Off: they are back, at once and with a new picture.
        page.draw();
        page.command(br#"{"do":"serious","on":false}"#);
        assert!(page.is_stale() && !page.scene.serious && page.look.sofa.len() == 1 && page.look.kept.len() == 1);
        assert_eq!(json!({ "act": "serious", "on": false }), said(&mut page)["acts"].as_array().and_then(|acts| acts.last().cloned()).unwrap());
        assert!(page.set_state(all(true).as_bytes()) && !page.serious, "the helper tells of the press before");
        page.command(br#"{"do":"select","key":"s"}"#);
        assert_eq!(json!("Delete from Classroom"), said(&mut page)["card"]["leave"]);
        // Another window switches it on while this card is open.
        page.switched = time::MIN;
        assert!(page.set_state(all(true).as_bytes()));
        assert!(page.shown == Shown::Nothing && page.serious && page.is_stale());
        assert!(said(&mut page).as_object().unwrap()["card"].is_null());
        // A helper from before this mode says nothing about it.
        assert!(page.set_state(json!({ "tables": [a], "sofa": [s] }).to_string().as_bytes()));
        assert!(!page.serious && page.look.sofa.len() == 1);
    }

    #[test]
    fn the_sofa_can_go_without_serious_mode_and_whoever_rests_can_return() {
        let at = iso(now());
        let one = |id: &str| json!({ "sessionId": id, "status": "Finished", "firstSeen": at, "lastSeen": at, "completedAt": at, "t3Environment": "e", "t3Thread": id });
        let mut page = page(&json!({ "tables": [one("a")], "sofa": [one("s")] }));
        page.command(br#"{"do":"select","key":"s"}"#);
        let card = said(&mut page)["card"].clone();
        assert_eq!((json!("Delete from Classroom"), json!(true), json!("Not checked"), json!(true)), (card["leave"].clone(), card["canReturn"].clone(), card["done"].clone(), card["unchecked"].clone()));
        page.command(br#"{"do":"return","key":"s"}"#);
        assert_eq!(json!([{ "act": "return", "key": "s" }]), said(&mut page)["acts"]);
        page.command(br#"{"do":"sofa","on":false}"#);
        assert!(page.shown == Shown::Nothing && page.scene.no_sofa && !page.scene.serious && page.look.sofa.is_empty());
        page.command(br#"{"do":"select","key":"a"}"#);
        let news = said(&mut page);
        assert_eq!((json!([{ "act": "sofa", "on": false }]), json!("Remove Claude"), json!(false)), (news["acts"].clone(), news["card"]["leave"].clone(), news["card"]["canReturn"].clone()));
        page.command(br#"{"do":"sofa","on":true}"#);
        assert!(!page.is_bare() && page.look.sofa.len() == 1);
    }

    #[test]
    fn next_step_never_leads_to_whoever_was_removed() {
        let one = |id: &str, status: &str| json!({ "sessionId": id, "status": status, "lastSeen": iso(now()), "completedAt": iso(now()) });
        let mut page = Page::new();
        let state = |tables: Value, sofa: Value| json!({ "monitoring": true, "serious": true, "tables": tables, "sofa": sofa }).to_string();
        assert!(page.set_state(state(json!([one("a", "Finished"), one("b", "NeedsYou")]), json!([one("s", "Finished")])).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        page.command(br#"{"do":"dismiss","key":"a"}"#);
        assert_eq!(Some("b"), page.scene.selected_key.as_deref());
        assert!(page.set_state(state(json!([]), json!([one("a", "Finished"), one("s", "Finished")])).as_bytes()));
        assert!(page.shown == Shown::Nothing && page.header.empty && page.header.next == NextStep::Nobody);
        page.command(br#"{"do":"nextStep"}"#);
        page.command(br#"{"do":"step","on":true}"#);
        assert!(page.shown == Shown::Nothing);
    }

    #[test]
    fn the_label_removes_like_the_card_in_serious_mode() {
        let at = iso(now());
        let state = json!({ "serious": true, "tables": [{ "sessionId": "a", "status": "Finished", "firstSeen": at, "lastSeen": at, "completedAt": at, "t3Environment": "e", "t3Thread": "t" }] });
        let mut page = page(&state);
        page.take();
        // The × is somewhere at its label.
        let acts = (0..900).step_by(5).flat_map(|y| (0..700).step_by(5).map(move |x| Point::new(x as f64, y as f64))).find_map(|at| {
            page.command(br#"{"do":"close"}"#);
            page.scene.show_all();
            page.moved(at);
            page.pressed(at, false, false);
            page.released(at, false);
            said(&mut page)["acts"].as_array().cloned()
        });
        assert_eq!(Some(json!([{ "act": "dismiss", "key": "a" }])), acts.map(Value::Array));
        assert_eq!(Some(SERIOUS_LESSON), page.scene.lesson());
    }

    #[test]
    fn whoever_once_chose_a_theme_keeps_it() {
        for (chosen, theme) in [("", FigureTheme::Cubes), ("Robots", FigureTheme::Robots), ("Pips", FigureTheme::Pips), ("Slabs", FigureTheme::Slabs)] {
            assert_eq!(theme, page(&json!({ "theme": chosen })).scene.characters());
        }
    }

    #[test]
    fn an_open_lesson_about_the_sofa_ends_with_it() {
        let mut page = page(&json!({}));
        page.scene.teach(SOFA_LESSON);
        page.command(br#"{"do":"showThemes"}"#);
        assert_eq!(json!(false), said(&mut page)["card"]["serious"]);
        page.command(br#"{"do":"serious","on":true}"#);
        let news = said(&mut page);
        assert_eq!((json!(true), json!("")), (news["card"]["serious"].clone(), news["header"]["advice"].clone()));
    }

    #[test]
    fn a_click_shows_the_card_and_its_button_opens_the_chat() {
        let at = iso(now());
        let mut state = json!({ "tables": [{ "sessionId": "a", "t3Environment": "e", "t3Thread": "t", "firstSeen": at, "lastSeen": at, "lastSentAt": at }] });
        state["tables"][0]["status"] = serde_json::to_value(SessionStatus::Working).unwrap();
        let mut page = page(&state);
        page.take();
        click_on(&mut page, "a", false);
        let news = said(&mut page);
        assert_eq!((Value::Null, json!(true)), (news["acts"].clone(), news["card"]["hasLink"].clone()));
        assert_eq!(Some("a"), page.scene.selected_key.as_deref(), "the view comes closer");
        // Whoever has finished, too.
        state["tables"][0]["status"] = serde_json::to_value(SessionStatus::Finished).unwrap();
        state["tables"][0]["completedAt"] = json!(at);
        assert!(page.set_state(state.to_string().as_bytes()));
        page.command(br#"{"do":"close"}"#);
        page.take();
        click_on(&mut page, "a", false);
        let news = said(&mut page);
        assert_eq!((Value::Null, json!(true)), (news["acts"].clone(), news["card"]["hasLink"].clone()));
        page.command(br#"{"do":"open","key":"a"}"#);
        assert_eq!(json!([{ "act": "open", "key": "a" }, { "act": "uncover", "key": "a" }]), said(&mut page)["acts"]);
        // It is gone, and so is its card.
        assert!(page.set_state(b"{}"));
        let news = said(&mut page);
        assert_eq!((json!(true), Value::Null), (news["header"]["empty"].clone(), news["card"].clone()));
        assert!(page.shown == Shown::Nothing);
    }

    #[test]
    fn the_timeline_opens_and_closes() {
        let mut page = Page::new();
        assert!(page.set_state(b"{}"));
        page.command(br#"{"do":"showTimeline"}"#);
        assert_eq!(json!({ "kind": "timeline", "hours": 4 }), said(&mut page)["card"]);
        page.command(br#"{"do":"showTimeline","hours":12}"#);
        assert_eq!(json!({ "kind": "timeline", "hours": 12 }), said(&mut page)["card"]);
        page.command(br#"{"do":"showTimeline"}"#);
        assert!(page.shown == Shown::Nothing);
        let face = |key: &[u8]| page.face(key, 44, 1.0);
        assert!(face(b"a").iter().any(|p| *p != face(b"a")[0]) && face(b"\xff").len() == 44 * 44);
    }

    #[test]
    fn what_the_teacher_wants_to_be_given_stands_on_the_card() {
        const WISH: &str = "Send me the folder of the project.";
        // Without a step there is nothing else to tell, and the same while a command runs.
        for (status, steps, waits) in [(SessionStatus::Working, 0, false), (SessionStatus::Finished, 0, false), (SessionStatus::Working, 3, true), (SessionStatus::Working, 3, false)] {
            let at = iso(now());
            let session = |tip: &str| json!({ "monitoring": true, "tables": [{ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at,
                "lastSentAt": at, "completedAt": at, "tip": tip, "waits": waits, "trail": { "steps": steps } }] });
            let card = |tip: &str| {
                let mut page = page(&session(tip));
                page.command(br#"{"do":"select","key":"a"}"#);
                (page.find("a").unwrap().advice(now()), said(&mut page)["card"]["insight"]["tip"].clone())
            };
            assert_eq!(("Give it what it asks for.".to_owned(), json!(WISH)), card(WISH), "{status:?} {steps} {waits}");
            assert_ne!("Give it what it asks for.", card("").0);
        }
    }

    #[test]
    fn a_red_sign_also_knows_its_step() {
        let of = |trail: Value| {
            let mut page = page(&json!({ "monitoring": true, "tables": [{ "sessionId": "a", "status": "Working", "firstSeen": iso(now()), "lastSeen": iso(now()), "trail": trail }] }));
            page.command(br#"{"do":"select","key":"a"}"#);
            let how = said(&mut page)["card"]["insight"].clone();
            (how["steps"].clone(), how["did"].clone())
        };
        let steps = json!(["The tests failed", null, "The build failed"]);
        assert_eq!((steps.clone(), json!(["Test the page", "", "cargo build"])), of(json!({ "steps": 3, "recent": 5, "kinds": ["tests", "build"], "did": ["Test the page", "cargo build"] })));
        assert_eq!((steps, json!(["", "", ""])), of(json!({ "steps": 3, "recent": 5, "kinds": ["tests", "build"] })), "from an older helper");
    }

    #[test]
    fn thinking_is_never_what_it_does_now() {
        let doing = |activity: &str, status: SessionStatus, words: &str| {
            let at = iso(now());
            let mut page = page(&json!({ "tables": [{ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "activity": activity,
                "plan": { "todo": [{ "id": "1", "words": words, "state": "now", "from": at }] } }] }));
            page.command(br#"{"do":"select","key":"a"}"#);
            said(&mut page)["card"]["doing"].clone()
        };
        // In as few words as in the list of its steps.
        assert_eq!("Fix bug", doing("Thinking", SessionStatus::Working, "Fix the bug"));
        assert_eq!("Fix bug", doing("Subagent · Thinking", SessionStatus::Working, "Fix the bug"));
        assert_eq!("", doing("Thinking", SessionStatus::Working, ""));
        assert_eq!("", doing("Thinking", SessionStatus::Idle, "Fix the bug"));
        assert_eq!("Edit: a.rs", doing("Edit: a.rs", SessionStatus::Working, "Fix the bug"));
    }

    #[test]
    fn advanced_monitoring_shows_how_it_goes_and_the_steps() {
        let (at, began) = (iso(now() - 5 * MINUTE), iso(now() - 2 * MINUTE));
        let state = |on: bool, status: SessionStatus| {
            let steps = json!([{ "id": "1", "words": "Find the bug", "state": "done", "from": at, "until": began },
                { "id": "2", "words": "Fix the bug", "why": "It crashes.", "state": "now", "from": began },
                { "id": "3", "words": "Run all tests", "state": "next" }]);
            json!({ "monitoring": on, "tables": [{ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at,
                "lastSeen": iso(now()), "completedAt": iso(now() - MINUTE), "trail": { "steps": 3 }, "plan": { "todo": steps } }] }).to_string()
        };
        let mut page = Page::new();
        assert!(page.set_state(state(false, SessionStatus::Working).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        let news = said(&mut page);
        assert_eq!(json!(false), news["header"]["monitoring"]);
        assert_eq!((Value::Null, Value::Null), (news["card"]["way"].clone(), news["card"]["insight"].clone()));
        page.command(br#"{"do":"monitoring","on":true}"#);
        let news = said(&mut page);
        assert_eq!(json!([{ "act": "monitoring", "on": true }]), news["acts"]);
        assert!(page.set_state(state(true, SessionStatus::Working).as_bytes()));
        let way = &news["card"]["way"];
        assert_eq!((json!(true), json!(true), json!(true)), (news["header"]["monitoring"].clone(), way["own"].clone(), way["runs"].clone()));
        assert!(news["card"]["insight"]["head"].is_string());
        let states: Vec<_> = way["steps"].as_array().unwrap().iter().map(|s| s["state"].as_str().unwrap()).collect();
        assert_eq!(vec!["done", "now", "next"], states);
        // The clock was read twice for that.
        assert!((way["steps"][0]["took"].as_i64().unwrap() - 3 * MINUTE).abs() < 5);
        assert_eq!(Value::Null, way["steps"][0]["since"]);
        assert_eq!((json!("It crashes."), Value::Null), (way["steps"][1]["why"].clone(), way["steps"][1]["took"].clone()));
        assert!((way["steps"][1]["since"].as_i64().unwrap() - time::parse(&began).unwrap()).abs() < 5);
        // It has stopped, and so has the clock of its step.
        assert!(page.set_state(state(true, SessionStatus::Finished).as_bytes()));
        let step = said(&mut page)["card"]["way"]["steps"][1].clone();
        assert_eq!(Value::Null, step["since"]);
        assert!((step["took"].as_i64().unwrap() - MINUTE).abs() < 1000, "{step}");
    }

    #[test]
    fn a_done_step_shows_what_came_out_of_it_and_a_stop_why() {
        let card = |status: &str| {
            let steps = json!([{ "id": "1", "words": "Find the bug", "state": "done", "found": "It is the clock." }, { "id": "2", "words": "Read it", "state": "done" },
                { "id": "3", "words": "Fix the bug", "state": "now", "found": "Not over yet" }]);
            let at = iso(now());
            let state = json!({ "monitoring": true, "tables": [{ "sessionId": "a", "status": status, "blocker": "No access", "firstSeen": at, "lastSeen": at, "completedAt": at, "plan": { "todo": steps } }] });
            let mut page = page(&state);
            page.command(br#"{"do":"select","key":"a"}"#);
            said(&mut page)["card"].clone()
        };
        let steps = card("Working")["way"]["steps"].clone();
        assert_eq!([json!("It is the clock."), Value::Null, Value::Null], [0, 1, 2].map(|i| steps[i]["found"].clone()));
        assert!(steps[1].get("found").is_none());
        let blocked = |status: &str| card(status)["blocked"].as_str().unwrap_or_default().to_owned();
        assert_eq!(["No access", "No access", "No access", ""], ["Working", "NeedsYou", "Finished", "Idle"].map(blocked));
    }

    #[test]
    fn next_step_goes_from_one_who_needs_the_person_to_the_next() {
        let at = iso(now());
        let one = |id: &str, status: SessionStatus| {
            json!({ "sessionId": id, "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "completedAt": at })
        };
        let state = |on: bool, tables: Value| json!({ "monitoring": on, "tables": tables }).to_string();
        let waiting = json!([one("a", SessionStatus::NeedsYou), one("b", SessionStatus::NeedsYou), one("c", SessionStatus::Idle)]);
        let chosen = |page: &Page| page.scene.selected_key.clone().unwrap_or_default();
        let mut page = Page::new();
        assert!(page.set_state(state(false, waiting.clone()).as_bytes()));
        assert!(page.productive.is_none() && page.scene.teacher.is_none() && page.shown == Shown::Nothing);
        page.command(br#"{"do":"monitoring","on":true}"#);
        assert_eq!(json!([{ "act": "monitoring", "on": true }]), said(&mut page)["acts"]);
        assert!(page.set_state(state(true, waiting.clone()).as_bytes()));
        let first = chosen(&page);
        assert!(["a", "b"].contains(&&*first) && page.scene.teacher.as_ref().is_some_and(|c| !c.is_empty()));
        // It stays there until the person leaves.
        assert!(page.set_state(state(true, waiting.clone()).as_bytes()));
        assert_eq!(first, chosen(&page));
        page.command(br#"{"do":"close"}"#);
        assert!(page.shown == Shown::Nothing && page.scene.teacher.as_ref().is_some_and(|c| c.starts_with("Somebody needs you.")), "it does not jump");
        page.command(br#"{"do":"nextStep"}"#);
        let second = chosen(&page);
        assert!(["a", "b"].contains(&&*second) && second != first);
        assert_eq!(json!(second), said(&mut page)["card"]["key"]);
        // The button is gray and off while the one in view still needs something. After "Close" it is green again, and goes back to the first one.
        page.command(br#"{"do":"nextStep"}"#);
        assert_eq!((second, NextStep::Later), (chosen(&page), page.header.next));
        page.command(br#"{"do":"close"}"#);
        assert!(page.header.next == NextStep::Go && page.scene.teacher_leads);
        page.command(br#"{"do":"nextStep"}"#);
        assert_eq!(first, chosen(&page));
        // The person looks at somebody else, and at the settings.
        page.command(br#"{"do":"select","key":"c"}"#);
        assert!(page.set_state(state(true, waiting).as_bytes()));
        assert_eq!("c", chosen(&page));
        page.command(br#"{"do":"showThemes"}"#);
        assert!(page.shown == Shown::Themes && page.scene.teacher.as_ref().is_some_and(|c| c.starts_with("Somebody")), "it is always there");
        // Not while a button is down.
        page.shown = Shown::Nothing;
        page.pressed(Point::new(1.0, 1.0), false, false);
        page.refresh();
        assert!(page.shown == Shown::Nothing);
        page.lost();
        assert!(page.set_state(state(true, json!([one("c", SessionStatus::Idle)])).as_bytes()));
        assert_eq!((Some(Productive::OFFER), ""), (page.scene.teacher.as_deref(), &*chosen(&page)));
        said(&mut page);
        page.follow_teacher();
        assert_eq!(json!({ "cheer": true }), said(&mut page));
        page.command(br#"{"do":"cheer","name":"5X!"}"#);
        assert_eq!(json!("5X!"), said(&mut page)["header"]["advice"]);
        page.command(br#"{"do":"endLesson"}"#);
        page.switched = time::MIN;
        assert!(page.set_state(state(false, json!([])).as_bytes()));
        assert!(page.productive.is_none() && page.scene.teacher.is_none());
    }

    #[test]
    fn whoever_goes_to_the_sofa_leads_to_the_next_one() {
        let one = |id: &str, status: &str| json!({ "sessionId": id, "status": status, "lastSeen": iso(now()), "completedAt": iso(now()) });
        let state = |on: bool, tables: Value| json!({ "monitoring": on, "tables": tables }).to_string();
        let shown = |page: &Page| page.scene.selected_key.clone().unwrap_or_default();
        for (on, tables, next) in [
            (true, json!([one("a", "Finished"), one("b", "NeedsYou")]), "b"),
            (true, json!([one("a", "Finished"), one("b", "Finished")]), "b"),
            (true, json!([one("a", "Finished"), one("b", "Idle")]), ""),
            (false, json!([one("a", "Finished"), one("b", "NeedsYou")]), ""),
        ] {
            let mut page = Page::new();
            assert!(page.set_state(state(on, tables.clone()).as_bytes()));
            page.command(br#"{"do":"select","key":"a"}"#);
            page.command(br#"{"do":"dismiss","key":"a"}"#);
            assert_eq!(next, shown(&page), "{tables}");
            assert!(page.news.acts.contains(&RoomAct::Dismiss { key: "a".into() }));
            // The next news does not take the person anywhere else.
            assert!(page.set_state(state(on, json!([tables[1], one("c", "NeedsYou")])).as_bytes()));
            assert_eq!(next, shown(&page), "{tables}");
        }
    }

    #[test]
    fn next_step_invites_once_the_session_has_what_it_needs() {
        let one = |id: &str, tip: &str| json!({ "sessionId": id, "status": "Working", "lastSeen": iso(now()), "tip": tip });
        let state = |a: Value| json!({ "monitoring": true, "tables": [a, one("b", "Give me the login")] }).to_string();
        let invites = |page: &mut Page| said(page)["header"]["next"].clone();
        let mut page = Page::new();
        assert!(page.set_state(state(one("a", "Give me a card")).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        assert_eq!(json!("later"), invites(&mut page));
        assert!(!page.scene.teacher_leads, "a click on the teacher does nothing yet");
        page.command(br#"{"do":"answered","key":"a","tip":"What it asked before"}"#);
        assert!(page.header.next == NextStep::Later, "it has asked for something else since then");
        page.command(br#"{"do":"answered","key":"a","tip":"Give me a card"}"#);
        assert_eq!(json!("go"), invites(&mut page));
        assert!(page.set_state(state(one("a", "Now a second card")).as_bytes()));
        assert_eq!(json!("later"), invites(&mut page), "it asks for something else");
        assert!(page.set_state(state(one("a", "")).as_bytes()));
        assert_eq!(json!("go"), invites(&mut page));
        assert!(page.scene.teacher_leads);
        page.command(br#"{"do":"nextStep"}"#);
        assert_eq!((json!("nobody"), Some("b")), (invites(&mut page), page.scene.selected_key.as_deref()));
        // Nobody else needs the person.
        assert!(page.set_state(json!({ "monitoring": true, "tables": [one("b", "")] }).to_string().as_bytes()));
        page.command(br#"{"do":"close"}"#);
        assert!(page.header.next == NextStep::Nobody);
        assert!(page.set_state(state(one("a", "Give me a card")).as_bytes()));
        assert!(page.header.next == NextStep::Go, "also when nobody is in view");
    }

    #[test]
    fn next_step_waits_until_the_person_has_looked_at_the_result() {
        let one = |id: &str, done: i64, pull: bool| json!({ "sessionId": id, "status": "Finished", "lastSeen": iso(now()), "completedAt": iso(now() / MINUTE * MINUTE - done),
            "pull": pull.then(|| json!({ "link": "https://github.com/me/a/pull/1", "waits": true })) });
        let state = |done: i64, pull: bool| json!({ "monitoring": true, "tables": [one("a", done, pull), { "sessionId": "b", "status": "NeedsYou", "lastSeen": iso(now()) }] }).to_string();
        let open = |pull: bool| {
            let mut page = Page::new();
            assert!(page.set_state(state(5000, pull).as_bytes()));
            page.command(br#"{"do":"select","key":"a"}"#);
            assert!(page.header.next == NextStep::Later && !page.scene.teacher_leads, "nobody has looked at it yet");
            page
        };
        let mut page = open(false);
        page.command(br#"{"do":"close"}"#);
        assert!(page.header.next == NextStep::Go, "whoever closes the card is done with it");
        let mut page = open(true);
        page.command(br#"{"do":"reviewed","key":"a"}"#);
        assert!(page.header.next == NextStep::Go && page.scene.teacher.as_deref() == Some(Productive::GO_ON));
        assert!(page.set_state(state(5000, true).as_bytes()));
        assert!(page.header.next == NextStep::Go, "it stays reviewed");
        assert!(page.set_state(state(1000, true).as_bytes()));
        assert!(page.header.next == NextStep::Later, "it has pushed more since then");
        page.command(br#"{"do":"reviewed","key":"a"}"#);
        page.command(br#"{"do":"nextStep"}"#);
        assert_eq!(Some("b"), page.scene.selected_key.as_deref());
        page.command(br#"{"do":"answered","key":"b","tip":""}"#);
        assert!(page.header.next == NextStep::Later, "the first one does not come again");
    }

    #[test]
    fn an_answer_counts_also_if_the_card_hides_the_tip() {
        for (tip, monitoring) in [("nothing, I'm good", true), ("Give me the port", false)] {
            let mut page = Page::new();
            let state = json!({ "monitoring": monitoring, "tables": [{ "sessionId": "a", "status": "NeedsYou", "lastSeen": iso(now()), "t3Environment": "e", "t3Thread": "t", "tip": tip, "answers": ["Yes", "No"],
                "questions": [{ "text": "Shall I go on?", "reply": true }] }] });
            assert!(page.set_state(state.to_string().as_bytes()));
            page.command(br#"{"do":"select","key":"a"}"#);
            let reply = |page: &Page| serde_json::to_value(&page.card).unwrap()["reply"].clone();
            assert_eq!(json!(false), reply(&page));
            page.command(br#"{"do":"answered","key":"a","tip":"What it asked before"}"#);
            assert_eq!(json!(false), reply(&page));
            page.command(br#"{"do":"answered","key":"a","tip":""}"#);
            assert_eq!(json!(true), reply(&page), "a second click must not send another one");
        }
    }

    #[test]
    fn whoever_was_answered_does_not_call_again() {
        let asks = |at: i64| json!({ "sessionId": "a", "status": "NeedsYou", "lastSeen": iso(now()), "t3Environment": "e", "t3Thread": "a",
            "questions": [{ "at": iso(now() / MINUTE * MINUTE - at * SECOND), "activity": "Shall I push it?", "action": "question", "reply": true }] });
        let state = |at: i64| json!({ "monitoring": true, "tables": [asks(at)] }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(50).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        assert_eq!(Some("Answer its question."), page.scene.teacher.as_deref());
        page.command(br#"{"do":"answered","key":"a","tip":""}"#);
        assert!(page.set_state(state(50).as_bytes()));
        assert_eq!(Some(Productive::SENT), page.scene.teacher.as_deref(), "it has not read it yet");
        page.command(br#"{"do":"close"}"#);
        assert!(page.header.next == NextStep::Nobody && page.scene.teacher.as_deref() != Some("Somebody needs you. Click me."));
        assert!(page.set_state(state(10).as_bytes()));
        assert_eq!(Some("Somebody needs you. Click me."), page.scene.teacher.as_deref(), "that is another question");
    }

    #[test]
    fn an_answer_counts_until_claude_asks_after_another_prompt() {
        let at = |minutes: i64| iso(now() / MINUTE * MINUTE - minutes * MINUTE);
        let one = |id: &str, asked: i64| json!({ "sessionId": id, "status": "Working", "lastSeen": iso(now()), "taskSentAt": at(asked),
            "tip": "Shall I go on?", "trail": { "steps": 3 }, "t3Environment": "e", "t3Thread": id });
        let state = |asked: i64| json!({ "monitoring": true, "tables": [one("a", asked), one("b", 5)] }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(5).as_bytes()));
        let look_at = |page: &mut Page, key: &str| {
            page.command(json!({ "do": "select", "key": key }).to_string().as_bytes());
            serde_json::to_value(&page.card).unwrap()["insight"]["answered"].clone()
        };
        assert_eq!(json!(false), look_at(&mut page, "a"));
        for key in ["a", "b"] {
            page.command(json!({ "do": "answered", "key": key, "tip": "Shall I go on?" }).to_string().as_bytes());
        }
        assert_eq!((json!(true), json!(true)), (look_at(&mut page, "b"), look_at(&mut page, "a")), "also after another one was answered");
        assert!(page.set_state(state(1).as_bytes()));
        assert_eq!((json!(true), json!(false)), (look_at(&mut page, "b"), look_at(&mut page, "a")), "the same words, but a new wish");
    }

    #[test]
    fn what_waits_in_t3_code_can_be_answered_on_the_card() {
        let one = |question: Value, thread: &str| json!({ "tables": [{ "sessionId": "a", "status": "NeedsYou", "lastSeen": iso(now()),
            "t3Environment": "e", "t3Thread": thread, "questions": [question] }] });
        let card = |question: Value, thread: &str| {
            let mut page = Page::new();
            assert!(page.set_state(one(question, thread).to_string().as_bytes()));
            page.command(br#"{"do":"select","key":"a"}"#);
            let card = |page: &Page| serde_json::to_value(&page.card).unwrap();
            let before = card(&page);
            page.command(br#"{"do":"answered","key":"a","tip":""}"#);
            (before["asks"] != "", before["reply"].clone(), card(&page)["reply"].clone())
        };
        let none = Value::Null;
        assert_eq!((true, none.clone(), none.clone()), card(json!({ "call": "c", "at": iso(5000) }), "t"));
        assert_eq!((true, none.clone(), none.clone()), card(json!({ "call": "AskUserQuestion", "reply": true }), "t"),
            "T3 Code keeps it when it closes");
        assert_eq!((true, none.clone(), none.clone()), card(json!({ "call": "ExitPlanMode" }), "t"), "a plan is approved here");
        assert_eq!((false, none.clone(), none.clone()), card(json!({ "call": "", "error": "overloaded" }), "t"));
        assert_eq!((false, none.clone(), none), card(json!({ "call": "c" }), ""), "it runs in a terminal");
        assert_eq!((false, json!(false), json!(true)), card(json!({ "call": "", "reply": true }), "t"), "a turn that ended with a question");
    }

    #[test]
    fn a_boost_is_sent_once_and_then_it_is_time_for_the_next_step() {
        // It failed again and again, and has asked for nothing.
        let one = |id: &str, thread: Option<&str>| {
            let open = json!([{ "trouble": { "kind": "tests" }, "action": "npm test", "times": 4, "since": 0 }]);
            json!({ "sessionId": id, "status": "Working", "lastSeen": iso(now()), "t3Environment": thread.map(|_| "e"), "t3Thread": thread,
                "trail": { "steps": 9, "open": open } })
        };
        let mut page = Page::new();
        assert!(page.set_state(json!({ "monitoring": true, "tables": [one("a", Some("t")), one("b", None)] }).to_string().as_bytes()));
        let boosts = |page: &mut Page, key: &str| {
            page.command(json!({ "do": "select", "key": key }).to_string().as_bytes());
            serde_json::to_value(&page.card).unwrap()["boosts"].clone()
        };
        let of_b = boosts(&mut page, "b");
        assert_eq!((json!("cause"), json!(false)), (of_b["first"].clone(), of_b["canSend"].clone()), "it runs in a terminal, so the person copies it");
        let of_a = boosts(&mut page, "a");
        assert_eq!((json!("cause"), json!(true), json!(false)), (of_a["first"].clone(), of_a["canSend"].clone(), of_a["sent"].clone()));
        assert!(of_a["all"].as_array().unwrap().len() >= 6 && page.header.next == NextStep::Later);
        assert_eq!((json!(2), json!("Stop and rethink")), (of_a["fits"].clone(), of_a["all"][1]["name"].clone()), "both light up");
        let fan_out = &of_a["all"][2];
        assert_eq!((json!("Fan out agents"), json!("#C9E8F2"), json!("\n\n")), (fan_out["name"].clone(), fan_out["color"].clone(), of_a["between"].clone()));
        for on in [false, true] {
            page.command(json!({ "do": "monitoring", "on": on }).to_string().as_bytes());
            assert_eq!(on, !boosts(&mut page, "a").is_null(), "only with advanced monitoring");
        }
        page.command(br#"{"do":"answered","key":"a"}"#);
        assert_eq!(json!(true), boosts(&mut page, "a")["sent"]);
        assert!(page.header.next == NextStep::Go);
        assert!(page.set_state(json!({ "monitoring": true, "tables": [one("a", Some("t"))] }).to_string().as_bytes()));
        assert_eq!(Some(Productive::SENT), page.scene.teacher.as_deref(), "nobody else needs the person, and this one has its message");
    }

    #[test]
    fn without_suggestions_nothing_speaks_of_a_boost() {
        let one = json!({ "sessionId": "a", "status": "Working", "lastSeen": iso(now()), "t3Environment": "e", "t3Thread": "a",
            "context": 190_000, "contextSize": 200_000 });
        let state = |no: bool| json!({ "monitoring": true, "noSuggestions": no, "tables": [one] }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(false).as_bytes()));
        assert!(page.header.suggestions && page.shown == Shown::Session("a".into(), None), "it could work better");
        page.command(br#"{"do":"suggestions","on":false}"#);
        assert!(page.news.acts.contains(&RoomAct::Suggestions { on: false }));
        let card = serde_json::to_value(&page.card).unwrap();
        assert_eq!((false, true, Value::Null), (page.header.suggestions, card["insight"].is_object(), card["boosts"].clone()), "the rest stays");
        assert!(!page.header.advice.contains("Send it"), "{}", page.header.advice);
        // Another page has switched them off: nobody is worth a visit now.
        let mut page = Page::new();
        assert!(page.set_state(state(true).as_bytes()));
        assert!(page.shown == Shown::Nothing && page.header.next == NextStep::Nobody);
    }

    #[test]
    fn a_boost_does_not_answer_the_tip() {
        let one = json!({ "sessionId": "a", "status": "Working", "lastSeen": iso(now()), "t3Environment": "e", "t3Thread": "a",
            "trail": { "steps": 9 }, "tip": "Tell me the port" });
        let mut page = Page::new();
        assert!(page.set_state(json!({ "monitoring": true, "tables": [one] }).to_string().as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        let sent = |page: &Page| {
            let card = serde_json::to_value(&page.card).unwrap();
            (card["insight"]["answered"].clone(), card["boosts"]["sent"].clone())
        };
        assert_eq!((json!(false), json!(false)), sent(&page));
        page.command(br#"{"do":"answered","key":"a"}"#);
        assert_eq!((json!(false), json!(true)), sent(&page), "Claude still waits for the port");
        page.command(br#"{"do":"answered","key":"a","tip":"Tell me the port"}"#);
        assert_eq!((json!(true), Value::Null), sent(&page), "it has enough to read for now");
    }

    #[test]
    fn next_step_knows_of_an_answer_that_arrives_after_the_person_left() {
        let one = |id: &str| json!({ "sessionId": id, "status": "Working", "lastSeen": iso(now()), "tip": "Give me a card" });
        let state = json!({ "monitoring": true, "tables": [one("a")] }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state.as_bytes()));
        page.command(br#"{"do":"close"}"#);
        assert!(page.header.next == NextStep::Go);
        page.command(br#"{"do":"answered","key":"a","tip":"Give me a card"}"#);
        assert!(page.header.next == NextStep::Nobody && page.shown == Shown::Nothing, "it has what it needs");
        // Switched off and on again, it is not taken for somebody who waits.
        for on in [false, true] {
            page.command(json!({ "do": "monitoring", "on": on }).to_string().as_bytes());
        }
        assert!(page.header.next == NextStep::Nobody && page.shown == Shown::Nothing);
    }

    #[test]
    fn a_click_on_a_note_leads_to_that_one_once() {
        let one = |id: &str| json!({ "sessionId": id, "status": "NeedsYou", "lastSeen": iso(now()) });
        let state = |key: &str, at: i64| json!({ "monitoring": true, "tables": [one("a"), one("b")], "lookAt": { "key": key, "at": at } }).to_string();
        for first in ["a", "b"] {
            let mut page = Page::new();
            assert!(page.set_state(state(first, 1).as_bytes()));
            assert_eq!(Some(first), page.scene.selected_key.as_deref(), "also in a page that has just been opened");
            assert_eq!(json!(first), said(&mut page)["card"]["key"]);
            page.command(br#"{"do":"close"}"#);
            assert!(page.set_state(state(first, 1).as_bytes()));
            assert!(page.shown == Shown::Nothing, "it was followed already");
            page.command(br#"{"do":"showThemes"}"#);
            assert!(page.set_state(state("gone", 2).as_bytes()) && page.shown == Shown::Themes);
            assert!(page.set_state(state("b", 3).as_bytes()));
            assert_eq!(Some("b"), page.scene.selected_key.as_deref());
        }
    }

    #[test]
    fn the_task_has_a_short_name_and_the_prompt_is_under_more() {
        let mut page = Page::new();
        let mut look = |more: Value| {
            let names = more["nickname"].as_str().map(|name| json!({ "a": name })).unwrap_or(json!({}));
            let mut one = json!({ "sessionId": "a", "status": "Working", "lastSeen": iso(now()), "task": "please make it all faster", "goal": "please make it all faster", "t3Title": "Faster search" });
            one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            assert!(page.set_state(json!({ "tables": [one], "names": names }).to_string().as_bytes()));
            page.command(br#"{"do":"select","key":"a"}"#);
            let short = serde_json::to_value(&page.card).unwrap()["task"].clone();
            page.command(br#"{"do":"more"}"#);
            (short, serde_json::to_value(&page.card).unwrap()["task"]["words"].clone())
        };
        let words = "please make it all faster";
        assert_eq!((json!({ "name": "", "words": words }), json!(words)), look(json!({})), "the name of its chat is above it already");
        assert_eq!((json!({ "name": "Add an index", "words": "" }), json!(words)), look(json!({ "taskName": "Add an index" })));
        assert_eq!(json!({ "name": "Faster search", "words": "" }), look(json!({ "nickname": "Bob" })).0);
        assert_eq!(json!({ "name": "", "words": "Now the page" }), look(json!({ "nickname": "Bob", "task": "Now the page" })).0, "that chat was named after another task");
    }

    #[test]
    fn nothing_jumps_when_the_one_in_view_leaves() {
        let one = |id: &str, status: &str| json!({ "sessionId": id, "status": status, "lastSeen": iso(now()) });
        let state = |on: bool, tables: Value| json!({ "monitoring": on, "tables": tables }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(false, json!([one("a", "Working")])).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        page.command(br#"{"do":"monitoring","on":true}"#);
        assert_eq!(Some("a"), page.scene.selected_key.as_deref());
        assert!(page.set_state(state(true, json!([one("a", "Working"), one("b", "NeedsYou")])).as_bytes()));
        assert!(page.set_state(state(true, json!([one("b", "NeedsYou")])).as_bytes()));
        assert!(page.shown == Shown::Nothing && page.header.next == NextStep::Go, "it waits for a click");
    }

    /// Some sessions of every kind. `at` decides which are there.
    fn anybody(mut at: u32) -> Value {
        let (now, mut tables, mut sofa) = (iso(now()), Vec::new(), Vec::new());
        let kinds = [SessionStatus::Working, SessionStatus::NeedsYou, SessionStatus::NeedsYou, SessionStatus::Finished, SessionStatus::Idle];
        for id in ["a", "b", "c", "d"] {
            let kind = at % 9;
            at /= 9;
            let more = [&SessionStatus::Finished, &SessionStatus::Working, &SessionStatus::NeedsYou];
            let Some(status) = kinds.get(kind as usize).or_else(|| more.get(kind as usize - 5).copied()) else { continue };
            let one = json!({ "sessionId": id, "status": serde_json::to_value(status).unwrap(), "firstSeen": now, "lastSeen": now, "completedAt": now,
                "t3Environment": "e", "t3Thread": id, "agents": if at.is_multiple_of(2) { json!([{ "id": "x", "at": now }]) } else { json!([]) },
                "tip": if kind == 6 { "Give me a card" } else { "" },
                // An error, or a question of its agent, which is on the card of its own if it is a session
                "questions": match kind {
                    2 => json!([{ "at": now, "error": "Overloaded" }]),
                    7 => json!([{ "at": now, "agent": if at.is_multiple_of(2) { "x" } else { "a" }, "action": "rm" }]),
                    _ => json!([]),
                },
                "docs": [{ "path": "/a.md", "at": now }] });
            if kind == 5 { sofa.push(one) } else { tables.push(one) }
        }
        json!({ "tables": tables, "sofa": sofa, "knowsWay": true })
    }

    #[test]
    fn a_monkey_finds_no_card_that_does_not_fit() {
        for seed in 1..9u32 {
            let mut dice = seed.wrapping_mul(0x9E37_79B9);
            let mut roll = |sides: u32| {
                dice ^= dice << 13;
                dice ^= dice >> 17;
                dice ^= dice << 5;
                dice % sides
            };
            let mut page = page(&anybody(roll(6561)));
            // What the helper has, and the card and the switches as the script knows them.
            let (mut state, mut helper, mut serious, mut no_sofa, mut card, mut header) = (anybody(1), false, false, false, Value::Null, Value::Null);
            for step in 0..1500 {
                let was = (page.shown.clone(), page.doc.is_some() || page.naming);
                let was_next = if page.header.next == NextStep::Go { "go" } else { "" };
                let key = ["a", "b", "c", "d", "nobody"][roll(5) as usize];
                let at = Point::new(roll(700) as f64, roll(900) as f64);
                let is_on = roll(2) == 0;
                let what = roll(33);
                let mut tell = |command: Value| page.command(command.to_string().as_bytes());
                match what {
                    0 => tell(json!({ "do": "close" })),
                    1 | 2 => tell(json!({ "do": "select", "key": key })),
                    3 => tell(json!({ "do": "more" })),
                    4 => tell(json!({ "do": "open", "key": key })),
                    5 => tell(json!({ "do": if is_on { "dismiss" } else { "remove" }, "key": key })),
                    6 => tell(json!({ "do": "rename", "key": key, "name": "Rosie" })),
                    7 | 8 => tell(json!({ "do": "doc", "path": "/a.md" })),
                    9 => tell(json!({ "do": "closeDoc" })),
                    10 => tell(json!({ "do": "showThemes" })),
                    11 => tell(json!({ "do": "showTimeline" })),
                    12 => tell(json!({ "do": "wholeRoom" })),
                    13 | 14 => tell(json!({ "do": "monitoring", "on": is_on })),
                    15 | 16 => tell(json!({ "do": "nextStep" })),
                    17 => page.wheel(at, roll(9) as f64 - 4.0),
                    18 => page.pressed(at, is_on, roll(4) == 0),
                    19 => page.moved(at),
                    20 => page.released(at, is_on),
                    21 => page.lost(),
                    22 => page.switched = time::MIN,
                    23 => tell(json!({ "do": "answered", "key": key, "tip": "Give me a card" })),
                    24 => tell(json!({ "do": "step", "on": is_on })),
                    25 => tell(json!({ "do": "serious", "on": is_on })),
                    26 => tell(json!({ "do": "watch", "on": is_on })),
                    27 => tell(json!({ "do": "fine", "key": key })),
                    28 => tell(json!({ "do": "sofa", "on": is_on })),
                    29 => tell(json!({ "do": "return", "key": key })),
                    30 => tell(json!({ "do": "showRules" })),
                    31 => tell(json!({ "do": "notNow", "key": key })),
                    _ => {
                        if roll(3) == 0 {
                            state = anybody(roll(6561));
                        }
                        state["monitoring"] = json!(helper);
                        state["serious"] = json!(serious);
                        state["noSofa"] = json!(no_sofa);
                        assert!(page.set_state(state.to_string().as_bytes()));
                    }
                }
                if step % 9 == 0 {
                    page.draw();
                }
                let news = said(&mut page);
                for act in news["acts"].as_array().into_iter().flatten() {
                    if act["act"] == "monitoring" {
                        helper = act["on"] == true;
                    }
                    if act["act"] == "serious" {
                        serious = act["on"] == true;
                    }
                    if act["act"] == "sofa" {
                        no_sofa = act["on"] == false;
                    }
                }
                if let Some(new) = news.get("card") {
                    card = new.clone();
                }
                if news.get("header").is_some() {
                    header = news["header"].clone();
                }
                // Nobody rests without a sofa, and only its switch speaks of it.
                assert_eq!((page.serious, page.no_sofa, json!(page.is_bare())), (page.scene.serious, page.scene.no_sofa, header["bare"].clone()));
                let sofa = format!("{card} {header}").replace("toSofa", "").replace("\"sofa\":", "").to_lowercase().contains("sofa");
                assert!(!page.is_bare() || page.look.sofa.is_empty() && page.shown != Shown::Finished && !sofa, "seed {seed}, step {step}, {what}: {card} {header}");
                let said = format!("seed {seed}, step {step}, {what}: {card} {header}");
                if let (15 | 16, "go", false, true) = (what, was_next, page.is_pressed, page.monitoring) {
                    let to = page.scene.selected_key.as_deref();
                    assert!(to.is_some_and(|to| !matches!(&was.0, Shown::Session(key, _) if key == to)), "green, but it went nowhere: {said}");
                }
                // With nobody in view, whoever needs help makes it green, also right after the person has left them.
                if page.productive.is_some() && !matches!(page.shown, Shown::Session(..)) {
                    let needy = page.look.tables.iter().any(|s| s.status_at(now()) == SessionStatus::NeedsYou || s.failure().is_some());
                    assert!(!needy || header["next"] == "go", "{said}");
                    assert!(page.scene.teacher.is_some(), "{said}");
                }
                // Whoever is in view needs nothing and somebody else has a question: time to go on.
                if let (true, Shown::Session(key, _)) = (page.productive.is_some(), &page.shown) {
                    let is_fine = page.find(key).is_some_and(|s| match s.status_at(now()) {
                        SessionStatus::Idle => true,
                        SessionStatus::Working => s.tip.is_empty(),
                        _ => false,
                    });
                    let is_other = |s: &Arc<Session>| s.key() != key && s.questions.iter().all(|q| q.agent != *key);
                    let asks = |s: &Arc<Session>| is_other(s) && s.status_at(now()) == SessionStatus::NeedsYou;
                    assert!(!is_fine || !page.look.tables.iter().any(asks) || header["next"] == "go", "{said}");
                }
                assert_eq!(serde_json::to_value(&page.card).unwrap(), card, "{said}");
                assert_eq!(json!(page.monitoring), header["monitoring"], "{said}");
                assert_eq!(page.productive.is_some(), page.monitoring, "{said}");
                let shown = match &page.shown {
                    Shown::Session(key, _) => Some(key.clone()),
                    _ => None,
                };
                assert_eq!(shown, page.scene.selected_key, "{said}");
                assert_eq!(shown.is_some(), card["kind"] == "session" || card["kind"] == "doc", "{said}");
                assert!(shown.is_none_or(|key| page.find(&key).is_some() && card["key"] == *key), "{said}");
                assert!(page.productive.is_some() || page.scene.teacher.is_none(), "{said}");
                // News and the mouse never take somebody away who is there, nor what is read or written.
                if (what == 3 || what == 6 || what == 9 || what == 12 || what == 17 || what > 20 && what != 24 && what != 30) && was.0 != page.shown {
                    let is_gone = match &was.0 {
                        Shown::Session(key, agent) => agent.is_some() || page.find(key).is_none(),
                        Shown::Finished => page.look.sofa.is_empty(),
                        Shown::Nothing => true,
                        _ => false,
                    };
                    assert!(is_gone || page.productive.is_some() && !was.1, "{said}");
                }
            }
        }
    }

    #[test]
    fn switches_that_are_pressed_fast_do_not_jump_back() {
        let at = iso(now());
        let status = serde_json::to_value(SessionStatus::NeedsYou).unwrap();
        let needy = |id: &str| json!({ "sessionId": id, "status": status, "firstSeen": at, "lastSeen": at, "docs": [{ "path": "/a.md", "at": at }] });
        let tables = json!([needy("a"), needy("b")]);
        let state = |on: bool| json!({ "monitoring": on, "tables": tables }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(false).as_bytes()));
        for on in [true, false, true] {
            page.command(json!({ "do": "monitoring", "on": on }).to_string().as_bytes());
        }
        let first = page.scene.selected_key.clone();
        assert!(first.is_some());
        page.take();
        // The helper tells of each press, one after the other.
        for on in [false, true, false, true] {
            assert!(page.set_state(state(on).as_bytes()));
            assert_eq!(Value::Null, said(&mut page));
            assert!(page.productive.is_some() && first == page.scene.selected_key);
        }
        // Later its word counts again: another page has switched it off.
        page.switched = time::MIN;
        assert!(page.set_state(state(false).as_bytes()));
        assert!(page.productive.is_none());
        // Another page switches it on, but here somebody reads.
        page.command(br#"{"do":"select","key":"b"}"#);
        page.command(br#"{"do":"doc","path":"/a.md"}"#);
        assert!(page.set_state(state(true).as_bytes()));
        assert!(page.productive.is_some() && page.doc.is_some() && page.scene.selected_key.as_deref() == Some("b"));
        // Whoever asks for it here is taken there, also from the timeline.
        page.command(br#"{"do":"monitoring","on":false}"#);
        page.command(br#"{"do":"showTimeline"}"#);
        page.command(br#"{"do":"monitoring","on":true}"#);
        assert!(matches!(page.shown, Shown::Session(..)));
    }

    #[test]
    fn a_file_is_read_while_the_session_works() {
        let at = iso(now());
        let doc = |path: &str, agent: &str| json!({ "path": path, "at": at, "agent": agent, "agentName": agent });
        let state = |docs: Value| json!({ "tables": [{ "sessionId": "a", "folder": "/code/blog", "firstSeen": at, "lastSeen": at, "docs": docs }] }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(json!([doc("/code/blog/docs/a.md", ""), doc("/code/blog/b.md", "x")])).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        assert_eq!(json!([]), said(&mut page)["card"]["docs"], "only behind \"More\"");
        page.command(br#"{"do":"more"}"#);
        let card = said(&mut page)["card"].clone();
        assert_eq!((json!("/code/blog/docs/a.md"), json!("a.md")), (card["docs"][0]["path"].clone(), card["docs"][0]["name"].clone()));
        page.command(br#"{"do":"doc","path":"/etc/other.md"}"#);
        assert_eq!(Value::Null, said(&mut page), "nobody has read it");
        page.command(br#"{"do":"doc","path":"/code/blog/b.md"}"#);
        assert_eq!(json!({ "kind": "doc", "key": "a", "path": "/code/blog/b.md", "name": "b.md", "n": 1, "status": "Idle", "color": "#4A5868", "urgent": false }), said(&mut page)["card"]);
        // Another one was read, and later it is not listed any more.
        assert!(page.set_state(state(json!([doc("/c.md", ""), doc("/code/blog/docs/a.md", ""), doc("/code/blog/b.md", "x")])).as_bytes()));
        assert_eq!(json!(2), said(&mut page)["card"]["n"]);
        assert!(page.set_state(state(json!([doc("/c.md", "")])).as_bytes()));
        assert_eq!((json!("doc"), Value::Null), { let c = &said(&mut page)["card"]; (c["kind"].clone(), c["n"].clone()) });
        page.command(br#"{"do":"closeDoc"}"#);
        assert_eq!(json!("session"), said(&mut page)["card"]["kind"]);
    }

    #[test]
    fn whoever_reads_a_file_sees_how_its_reader_is() {
        let at = iso(now());
        let state = |status: SessionStatus| json!({ "tables": [{ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "completedAt": at,
            "docs": [{ "path": "/b.md", "at": at }] }] }).to_string();
        let mut page = Page::new();
        assert!(page.set_state(state(SessionStatus::Working).as_bytes()));
        page.command(br#"{"do":"select","key":"a"}"#);
        page.command(br#"{"do":"doc","path":"/b.md"}"#);
        for status in [SessionStatus::Working, SessionStatus::NeedsYou, SessionStatus::Finished] {
            assert!(page.set_state(state(status).as_bytes()));
            let doc = said(&mut page)["card"].clone();
            assert_eq!((&json!("doc"), &json!(0)), (&doc["kind"], &doc["n"]));
            page.command(br#"{"do":"closeDoc"}"#);
            let card = said(&mut page)["card"].clone();
            for part in ["status", "color", "urgent"] {
                assert_eq!(card[part], doc[part], "{status:?}");
            }
            page.command(br#"{"do":"doc","path":"/b.md"}"#);
        }
    }

    #[test]
    fn a_card_that_can_be_old_says_since_when() {
        let now = now();
        let heard = |status: SessionStatus, minutes: i64, more: Value| {
            let at = iso(now - minutes * classroom_core::MINUTE);
            let mut state = json!({ "tables": [{ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "lastSentAt": at, "t3Environment": "far",
                "agents": [{ "id": "x", "at": at }] }] });
            let (session, room): (Vec<_>, Vec<_>) = more.as_object().unwrap().clone().into_iter().partition(|(name, _)| !matches!(&**name, "monitoring" | "computers"));
            state["tables"][0].as_object_mut().unwrap().extend(session.into_iter().map(|(name, value)| if name == "ago" { ("endedAt".into(), json!(at)) } else { (name, value) }));
            state.as_object_mut().unwrap().extend(room);
            let mut page = page(&state);
            [None, Some("x".to_owned())].map(|agent| {
                page.select(Shown::Session("a".into(), agent));
                said(&mut page)["card"]["heard"].as_str().unwrap_or_default().to_owned()
            })
        };
        use SessionStatus::{Finished, NeedsYou, Working};
        let away = |away: bool| json!({ "computers": [{ "id": "far", "away": away }] });
        let none = [String::new(), String::new()];
        let some = |words: &str| [words.to_owned(), words.to_owned()];
        // All is well, also during a long step. An older helper does not know whether a computer is away.
        for more in [json!({}), away(false), json!({ "computers": [{ "id": "far", "state": "Connected" }] }), json!({ "computers": [{ "id": "other", "away": true }] })] {
            assert_eq!(none, heard(Working, 9, more.clone()), "{more}");
            assert_eq!(none, heard(NeedsYou, 600, more));
        }
        assert_eq!(some("Last news 9 min ago"), heard(Working, 9, away(true)));
        assert_eq!(some("Last news 2 h 5 min ago"), heard(NeedsYou, 125, away(true)));
        assert_eq!(none, heard(Working, 0, away(true)), "it has only just gone");
        assert_eq!(none[0], heard(Finished, 600, away(true))[0]);
        // Silent, or closed in the middle of its work
        assert_eq!(some("Last news 20 min ago"), heard(Working, 20, json!({})));
        assert_eq!(some("Last news 3 min ago"), heard(Working, 3, json!({ "ago": 0 })));
        // How it goes says the same.
        assert_eq!("", heard(Working, 20, json!({ "monitoring": true }))[0]);
        // Hostile times
        for at in ["0001-01-01T00:00:00Z", "9999-12-31T23:59:59Z"] {
            heard(Working, 3, json!({ "lastSeen": at, "lastBeat": at, "computers": [{ "id": "far", "away": true }] }));
        }
    }

    #[test]
    fn changed_files_are_only_told_while_the_person_wants_them() {
        let at = iso(now());
        // An older helper does not know the switch.
        let state = |files: Value| json!({ "tables": [{ "sessionId": "a", "firstSeen": at, "lastSeen": at, "trail": { "files": files }, "agents": [{ "id": "x", "at": at }] }] });
        let with = |on: bool, files: Value| { let mut state = state(files); state["changedFiles"] = on.into(); state.to_string() };
        let some = || json!([["src/a.rs", 2], ["b.rs", 1]]);
        let mut page = page(&state(some()));
        page.command(br#"{"do":"select","key":"a"}"#);
        page.command(br#"{"do":"more"}"#);
        let before = said(&mut page)["card"].clone();
        assert!(before.get("changed").is_none() && !before.to_string().contains("b.rs"), "off at first, and then there is no trace of it");
        page.command(br#"{"do":"showThemes"}"#);
        assert_eq!(json!(false), said(&mut page)["card"]["files"]);
        page.command(br#"{"do":"files","on":true}"#);
        assert_eq!(json!([{ "act": "files", "on": true }]), said(&mut page)["acts"]);
        assert!(page.set_state(with(true, some()).as_bytes()));
        assert_eq!(json!(true), said(&mut page)["card"]["files"]);
        // Everything else on the card stays as it was. The script shows the list only after a click.
        page.command(br#"{"do":"select","key":"a"}"#);
        assert!(said(&mut page)["card"].get("changed").is_none(), "only under More");
        page.command(br#"{"do":"more"}"#);
        let mut card = said(&mut page)["card"].clone();
        assert_eq!(Some(json!(["2", [["b.rs", 1], ["src/a.rs", 2]], ""])), card.as_object_mut().unwrap().remove("changed"));
        assert_eq!(before, card);
        // A click on one of them shows what was changed in it, and later edits are news. What is on no list is not asked for.
        page.command(br#"{"do":"changes","path":"/etc/passwd"}"#);
        assert_eq!(Value::Null, said(&mut page));
        page.command(br#"{"do":"changes","path":"src/a.rs"}"#);
        let card = said(&mut page)["card"].clone();
        assert_eq!((&json!("doc"), &json!("src/a.rs"), &json!("a.rs"), &json!(true), &json!(2)), (&card["kind"], &card["path"], &card["name"], &card["changes"], &card["n"]));
        assert!(page.set_state(with(true, json!([["src/a.rs", 3]])).as_bytes()));
        assert_eq!(json!(3), said(&mut page)["card"]["n"]);
        page.command(br#"{"do":"closeDoc"}"#);
        for (on, files) in [(true, json!([])), (false, some())] {
            assert!(page.set_state(with(true, some()).as_bytes()) && page.set_state(with(on, files).as_bytes()));
            assert_eq!(before, said(&mut page)["card"]);
        }
        assert!(page.set_state(with(true, some()).as_bytes()));
        page.select(Shown::Session("a".into(), Some("x".into())));
        assert!(said(&mut page)["card"].get("changed").is_none());
    }

    /// Everything of "Your way": one Claude at work and one that waits, rules, offers, and what `more` changes. "@" is the time of it all.
    fn your_way(more: Value) -> Value {
        let at = iso(now());
        let one = |id: &str, status: SessionStatus| json!({ "sessionId": id, "folder": "/code/blog", "status": serde_json::to_value(status).unwrap(), "task": "Explain a Deny", "firstSeen": at, "lastSeen": at, "lastSentAt": at,
            "taskSentAt": at, "t3Environment": "e", "t3Thread": id });
        let mut state = json!({ "knowsWay": true, "tables": [one("a", SessionStatus::Working), one("b", SessionStatus::Working)] });
        state["tables"][0]["nudge"] = json!({ "rule": "r1", "because": "No new button for what the chat can already do.", "say": "You added a button under Allow. Can the chat do that already?", "at": at, "taskSentAt": at });
        state["way"] = json!([{ "id": "r1", "words": "No new button for what the chat can already do.", "because": "You said: \"I can just send the reason\"", "at": at, "folder": "/code/blog" },
            { "id": "r0", "words": "Few controls, few words.", "because": "From CLAUDE.md", "at": "2026-05-04T12:00:00Z" }, { "words": "Nobody can forget this one." }]);
        state["offers"] = json!([{ "key": "a", "rule": { "id": "o1", "words": "Lists stay closed until I click.", "because": "You said: \"do not open it by itself\"", "at": at } },
            { "key": "a", "rule": { "id": "o2", "words": "Show me a picture of each change.", "because": "You asked 3 times", "at": at } }]);
        for (name, value) in more.as_object().into_iter().flatten() {
            match name.as_str() {
                "a" => value.as_object().into_iter().flatten().for_each(|(name, value)| state["tables"][0][name] = value.clone()),
                _ => state[name] = value.clone(),
            }
        }
        serde_json::from_str(&state.to_string().replace("\"@\"", &json!(at).to_string())).unwrap()
    }

    /// The card of this one, as the script gets it.
    fn card_of(state: &Value, key: &str) -> Value {
        let mut page = page(state);
        page.command(json!({ "do": "select", "key": key }).to_string().as_bytes());
        said(&mut page)["card"].clone()
    }

    #[test]
    fn a_question_by_a_rule_waits_for_everything_else_and_then_a_rule_is_offered() {
        let question = json!({ "id": "", "words": "You added a button under Allow. Can the chat do that already?", "because": "No new button for what the chat can already do." });
        let offer = json!({ "id": "o1", "words": "Lists stay closed until I click.", "because": "You said: \"do not open it by itself\"" });
        let card = |more: Value| card_of(&your_way(more), "a");
        let with = card(json!({}));
        assert_eq!((&question, &json!("Working"), &json!(false)), (&with["your"], &with["status"], &with["urgent"]));
        assert!(card_of(&your_way(json!({})), "b").get("your").is_none(), "only on its own card");
        // Nobody is called because of it.
        let header = |way: bool| { let page = page(&your_way(json!({ "monitoring": true, "knowsWay": way }))); (page.header.summary.clone(), page.header.waiting, page.header.next.clone() == NextStep::Nobody) };
        assert_eq!((header(false), 0, true), (header(true), header(true).1, header(true).2));
        // Then the first offer, and never both.
        let without = json!({ "nudge": Value::Null });
        assert_eq!(offer, card(json!({ "a": without }))["your"]);
        let over = json!({ "nudge": { "say": "Why?", "at": "@", "taskSentAt": "@", "isOver": true } });
        assert_eq!(offer, card(json!({ "a": over }))["your"]);
        assert_eq!(offer, card(json!({ "a": { "taskSentAt": iso(now() - MINUTE) } }))["your"], "the question was about another prompt");
        // Nobody loses a rule without seeing which one.
        let replaces = json!([{ "key": "a", "rule": { "id": "r0", "words": "Many controls.", "because": "You wrote it" } }]);
        assert_eq!(json!("You wrote it\nReplaces your rule: Few controls, few words."), card(json!({ "a": without, "offers": replaces }))["your"]["because"]);
        // What Claude or the teacher wants goes first.
        let say = json!({ "head": "It is off track", "seen": "It writes a game.", "say": "Stop.", "taskSentAt": "@" });
        let needs = serde_json::to_value(SessionStatus::NeedsYou).unwrap();
        let verdict = |proof: &str| json!({ "status": serde_json::to_value(SessionStatus::Finished).unwrap(), "completedAt": "@", "verdict": { "points": [{ "words": "It works", "proof": proof, "seen": "" }], "completedAt": "@" } });
        for (what, more) in [("a worry", json!({ "worry": say })), ("a tip of the teacher", json!({ "idea": say })), ("what is missing", verdict("missing")), ("a wish of Claude", json!({ "tip": "Give me a card" })),
            ("a question", json!({ "status": needs, "questions": [{ "at": "@", "reply": true, "activity": "Which one?" }] })),
            ("a permission", json!({ "status": needs, "questions": [{ "at": "@", "call": "c", "action": "rm" }] })), ("an error", json!({ "status": needs, "questions": [{ "at": "@", "error": "Overloaded" }] }))] {
            let card = card(json!({ "monitoring": true, "a": more }));
            assert!(card["kind"] == "session" && card.get("your").is_none(), "{what}: {card}");
        }
        for more in [json!({ "tip": "nothing, I'm good" }), verdict("met")] {
            assert_eq!(question, card(json!({ "monitoring": true, "a": more }))["your"], "that asks for nothing");
        }
    }

    #[test]
    fn the_buttons_of_your_way_only_tell_the_helper() {
        let mut page = page(&your_way(json!({})));
        page.command(br#"{"do":"select","key":"a"}"#);
        page.take();
        for (say, act) in [(json!({ "do": "way", "on": true }), json!({ "act": "way", "on": true })), (json!({ "do": "keep", "key": "o1" }), json!({ "act": "keep", "id": "o1" })),
            (json!({ "do": "drop", "key": "o1" }), json!({ "act": "drop", "id": "o1" })), (json!({ "do": "forget", "key": "r1" }), json!({ "act": "forget", "id": "r1" })), (json!({ "do": "back", "key": "n1" }), json!({ "act": "back", "id": "n1" })),
            (json!({ "do": "gather", "key": "a" }), json!({ "act": "gather", "key": "a" })), (json!({ "do": "notNow", "key": "a" }), json!({ "act": "notNow", "key": "a" }))] {
            page.command(say.to_string().as_bytes());
            assert_eq!(json!({ "acts": [act] }), said(&mut page), "and the card stays until the helper has news");
        }
        // The script sends these two itself, because it has to show what went wrong: see `sendTo`.
        let act = |json: Value| serde_json::from_value::<RoomAct>(json).unwrap();
        assert!(matches!(act(json!({ "act": "rule", "key": "", "text": "Few words.", "id": "" })), RoomAct::Rule { text } if text == "Few words."));
        assert!(matches!(act(json!({ "act": "say", "key": "a", "text": "Why?", "id": "1", "stop": false })), RoomAct::Say { key, text, stop: false, .. } if key == "a" && text == "Why?"));
    }

    #[test]
    fn the_list_has_the_rules_the_offers_and_the_projects_of_this_computer() {
        let mut state = your_way(json!({ "waySays": "Reading CLAUDE.md" }));
        let far = json!({ "sessionId": "f", "folder": "/srv/shop", "status": "Working", "firstSeen": iso(now()), "lastSeen": iso(now()), "t3Environment": "far", "t3Thread": "f" });
        state["tables"].as_array_mut().unwrap().push(far);
        state["computers"] = json!([{ "id": "far", "name": "far", "state": "Connected", "fine": true }]);
        let mut page = page(&state);
        page.command(br#"{"do":"showThemes"}"#);
        assert_eq!(json!("Reading CLAUDE.md"), said(&mut page)["card"]["way"]);
        page.command(br#"{"do":"showRules"}"#);
        let card = said(&mut page)["card"].clone();
        assert_eq!(json!({ "kind": "rules", "says": "Reading CLAUDE.md", "projects": [["a", "blog"]],
            "offers": [{ "id": "o1", "words": "Lists stay closed until I click.", "because": "You said: \"do not open it by itself\"" }, { "id": "o2", "words": "Show me a picture of each change.", "because": "You asked 3 times" }],
            "all": [{ "id": "r1", "words": "No new button for what the chat can already do.", "because": "Today  ·  Only in blog  ·  You said: \"I can just send the reason\"" },
                { "id": "r0", "words": "Few controls, few words.", "because": "4 May  ·  From CLAUDE.md" }], "never": [], "agenda": [] }), card);
        state["agenda"] = json!([{ "id": "g1", "words": "A page that needs no help.", "because": "Agenda: Goals", "at": "2026-05-04T12:00:00Z" }]);
        assert!(page.set_state(state.to_string().as_bytes()));
        assert_eq!(json!([{ "id": "g1", "words": "A page that needs no help.", "because": "4 May  ·  Agenda: Goals" }]), said(&mut page)["card"]["agenda"]);
        state["never"] = json!([{ "id": "n1", "words": "Use tabs.", "because": "You wrote this.", "at": "2026-05-04T12:00:00Z" }, { "words": "Nobody can bring this back." }]);
        assert!(page.set_state(state.to_string().as_bytes()));
        assert_eq!(json!([{ "id": "n1", "words": "Use tabs.", "because": "4 May  ·  You wrote this." }]), said(&mut page)["card"]["never"]);
        // News change it where it is, and it closes when the switch goes off.
        state["offers"] = json!([]);
        assert!(page.set_state(state.to_string().as_bytes()));
        assert_eq!(json!([]), said(&mut page)["card"]["offers"]);
        state["knowsWay"] = json!(false);
        assert!(page.set_state(state.to_string().as_bytes()));
        assert_eq!(Some(&Value::Null), said(&mut page).get("card"));
        page.command(br#"{"do":"showRules"}"#);
        assert_eq!(Value::Null, said(&mut page));
    }

    #[test]
    fn without_the_switch_there_is_no_trace_of_your_way() {
        // Off, and an older helper, which knows none of it.
        let mut older = your_way(json!({ "a": { "nudge": Value::Null } }));
        older.as_object_mut().unwrap().retain(|name, _| name == "tables");
        for state in [your_way(json!({ "knowsWay": false })), older] {
            assert!(!card_of(&state, "a").to_string().contains("\"your\""));
            let mut page = page(&state);
            page.command(br#"{"do":"showThemes"}"#);
            assert_eq!(Some(&Value::Null), said(&mut page)["card"].get("way"), "the switch is off");
        }
    }

    #[test]
    fn hostile_rules_are_only_text_and_never_a_crash() {
        let bad = "<img src=x onerror=alert(1)>\u{202e}\u{0}".repeat(300);
        for at in ["0001-01-01T00:00:00Z", "9999-12-31T23:59:59Z"] {
            let rule = json!({ "id": bad, "words": bad, "because": bad, "at": at, "folder": format!("{bad}/\\//") });
            let state = your_way(json!({ "way": [rule, null], "offers": [null, { "key": "b", "rule": rule }], "waySays": bad }));
            assert_eq!(json!(bad), card_of(&state, "b")["your"]["words"]);
            let mut page = page(&state);
            page.command(br#"{"do":"showRules"}"#);
            assert_eq!(json!(bad), said(&mut page)["card"]["all"][0]["words"]);
        }
    }

    #[test]
    fn the_card_of_an_agent_leaves_with_it() {
        let at = iso(now());
        let state = |agents: Value| json!({ "tables": [{ "sessionId": "a", "status": serde_json::to_value(SessionStatus::Working).unwrap(), "firstSeen": at, "lastSeen": at, "agents": agents,
            "docs": [{ "path": "/b.md", "at": at, "agent": "x" }] }] }).to_string();
        let both = state(json!([{ "id": "x", "name": "Plan", "at": at }, { "id": "y", "at": at }]));
        for reads in [false, true] {
            let mut page = Page::new();
            assert!(page.set_state(both.as_bytes()));
            page.select(Shown::Session("a".into(), Some("x".into())));
            assert_eq!("Plan", said(&mut page)["card"]["name"]);
            if reads {
                page.command(br#"{"do":"doc","path":"/b.md"}"#);
                page.take();
            }
            assert!(page.set_state(state(json!([{ "id": "y", "at": at }])).as_bytes()));
            assert_eq!(!reads, page.shown == Shown::Nothing);
            // Nothing is left of it after the reading.
            page.command(br#"{"do":"closeDoc"}"#);
            assert!(page.shown == Shown::Nothing && page.card.is_none());
        }
    }

    #[test]
    fn the_card_of_an_agent_tells_what_it_is_there_for() {
        let at = iso(now());
        let status = |status: SessionStatus| serde_json::to_value(status).unwrap();
        let state = |done: bool, more: Value| {
            let mut aide = json!({ "sessionId": "x", "folder": "general-purpose", "t3Title": "Review the parser", "status": status(SessionStatus::Working), "firstSeen": at, "lastSeen": at,
                "lastSentAt": at });
            aide.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({ "monitoring": true, "aides": [aide], "tables": [{ "sessionId": "a", "t3Title": "Boss", "status": status(SessionStatus::Working), "firstSeen": at, "lastSeen": at,
                "agents": [{ "id": "x", "name": "Review the parser", "at": at, "done": done }] }] })
        };
        let steps = |first: &str, second: &str| json!({ "todo": [{ "id": "1", "words": "Read code", "state": first, "from": at }, { "id": "2", "words": "List bugs", "state": second }] });
        let mut page = page(&state(false, json!({ "task": "Find all bugs", "activity": "Read: a.rs", "dod": "All bugs are listed", "plan": steps("now", "next") })));
        page.select(Shown::Session("a".into(), Some("x".into())));
        let card = said(&mut page)["card"].clone();
        assert_eq!((&json!("a"), &json!("Review the parser"), &json!("Boss"), &json!("Working")), (&card["key"], &card["name"], &card["leader"], &card["status"]));
        assert_eq!((&json!("Find all bugs"), &json!("Read: a.rs"), &json!("All bugs are listed"), &json!("")), (&card["task"]["words"], &card["doing"], &card["dod"], &card["done"]));
        assert_eq!((&json!("Read code"), &json!("now"), &json!("next")), (&card["way"]["steps"][0]["words"], &card["way"]["steps"][0]["state"], &card["way"]["steps"][1]["state"]));
        assert_eq!((&json!([["Type", "general-purpose"]]), &json!([]), &json!(""), &Value::Null), (&card["facts"], &card["rows"], &card["leave"], &card["boosts"]));

        // It is done, and whoever looks at it can read what it reports. Nobody has checked that.
        let done = json!({ "status": status(SessionStatus::Finished), "completedAt": at, "said": "Two bugs.", "plan": steps("done", "done") });
        let with_dod = |dod: &str| { let mut done = done.clone(); done["dod"] = dod.into(); state(true, done) };
        assert!(page.set_state(with_dod("All bugs are listed").to_string().as_bytes()));
        let card = said(&mut page)["card"].clone();
        assert_eq!((&json!("Done"), &json!("Not checked"), &json!("Two bugs."), &json!(false)), (&card["status"], &card["done"], &card["works"], &card["unchecked"]));
        assert!(page.set_state(with_dod("").to_string().as_bytes()));
        let card = said(&mut page)["card"].clone();
        assert_eq!((&json!(""), &json!("")), (&card["done"], &card["dod"]), "nobody said what it is");

        // Stopped by the person, or by an error.
        assert!(page.set_state(state(true, json!({ "status": status(SessionStatus::Idle) })).to_string().as_bytes()));
        assert_eq!("Ended", said(&mut page)["card"]["status"]);
        let error = json!({ "status": status(SessionStatus::NeedsYou), "questions": [{ "at": at, "error": "Overloaded" }] });
        assert!(page.set_state(state(true, error).to_string().as_bytes()));
        let card = said(&mut page)["card"].clone();
        assert_eq!((&json!("Stopped"), &json!([["Error", "Overloaded"]])), (&card["status"], &card["rows"]));
    }

    #[test]
    fn without_more_the_card_of_an_agent_is_as_before() {
        let at = iso(now());
        let mut page = page(&json!({ "monitoring": true, "tables": [{ "sessionId": "a", "status": serde_json::to_value(SessionStatus::Working).unwrap(), "firstSeen": at, "lastSeen": at,
            "agents": [{ "id": "x", "at": at }], "docs": [{ "path": "/b.md", "at": at, "agent": "x" }] }] }));
        page.select(Shown::Session("a".into(), Some("x".into())));
        let card = said(&mut page)["card"].clone();
        assert_eq!((&json!("Agent"), &json!("Working"), &json!("Read 1 .md file")), (&card["name"], &card["status"], &card["docsTitle"]));
        for part in ["task", "way", "insight", "boosts", "more", "reply", "verdict", "tokens"] {
            assert_eq!(Value::Null, card[part], "{part}");
        }
        for part in ["doing", "dod", "done", "works", "said", "leave", "asks"] {
            assert_eq!("", card[part], "{part}");
        }
        assert_eq!((json!([]), json!([])), (card["rows"].clone(), card["facts"].clone()));
    }

    #[test]
    fn the_sofa_is_cleared_at_once() {
        let mut page = page(&json!({ "sofa": [{ "sessionId": "a" }, { "sessionId": "b" }] }));
        page.command(br#"{"do":"clearSofa"}"#);
        assert_eq!(json!([{ "act": "clearSofa" }]), said(&mut page)["acts"]);
    }

    #[test]
    fn the_list_has_all_work_of_today_also_from_the_tables() {
        let now = now();
        // Milliseconds apart, so that midnight is hardly ever between them.
        let today = |order: i64| iso(now - order);
        let one = |id: &str, status: &str, at: String| json!({ "sessionId": id, "status": status, "completedAt": at, "firstSeen": at, "lastSeen": at, "lastSentAt": at });
        let old = iso(now - 24 * 60 * MINUTE);
        let mut late = one("late", "Finished", old.clone());
        late["lastSeen"] = json!(iso(now));
        let tables = json!([one("third", "Finished", today(2)), one("first", "Finished", today(0)), one("works", "Working", today(0)), late]);
        let sofa = json!([one("second", "Finished", today(1)), one("old", "Finished", old)]);
        let mut page = page(&json!({ "tables": tables, "sofa": sofa }));
        page.select(Shown::Finished);
        let news = said(&mut page);
        let all: Vec<_> = news["card"]["all"].as_array().unwrap().iter().map(|t| (t["key"].as_str().unwrap(), t["day"].as_str().unwrap())).collect();
        let key = |id: &str| page.look.tables.iter().chain(&page.look.sofa).find(|s| s.session_id == id).unwrap().key().to_owned();
        let keys = ["first", "second", "third", "old"].map(key);
        assert_eq!(vec![(&*keys[0], "Today"), (&*keys[1], ""), (&*keys[2], ""), (&*keys[3], "Yesterday")], all);
        // A click leads to the one at its table, and the sofa is cleared as before: the list goes, and nobody at the tables.
        page.command(json!({ "do": "select", "key": keys[0] }).to_string().as_bytes());
        assert!(matches!(&page.shown, Shown::Session(key, _) if *key == keys[0]));
        page.select(Shown::Finished);
        page.command(br#"{"do":"clearSofa"}"#);
        assert_eq!((json!([{ "act": "clearSofa" }]), 4), (said(&mut page)["acts"].clone(), page.look.tables.len()));
    }

    /// The rows of the card: what came of it, the time, and the day above it.
    fn rows(sofa: &[Arc<Session>], now: Time) -> Vec<(String, String, String)> {
        let card = serde_json::to_value(card::finished(sofa, [].iter(), now)).unwrap();
        let text = |task: &Value, part: &str| task[part].as_str().unwrap().to_owned();
        card["all"].as_array().unwrap().iter().map(|t| (text(t, "result"), text(t, "when"), text(t, "day"))).collect()
    }

    fn rested(more: Value) -> Arc<Session> {
        let mut all = json!({ "sessionId": "a", "status": "Finished", "dismissed": true });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Arc::new(serde_json::from_value(all).unwrap())
    }

    #[test]
    fn finished_tasks_stand_below_their_day() {
        let noon = {
            let at = local(1_790_000_000_000);
            1_790_000_000_000 - i64::from(at.hour) * 60 * MINUTE - i64::from(at.minute) * MINUTE - i64::from(at.second) * SECOND - i64::from(at.ms) + 12 * 60 * MINUTE
        };
        let midnight = noon - 12 * 60 * MINUTE;
        let sofa: Vec<_> = [noon, midnight, midnight - MINUTE, midnight - 24 * 60 * MINUTE, midnight - 24 * 60 * MINUTE - MINUTE].map(|at| rested(json!({ "completedAt": iso(at) }))).into();
        let days = |now: Time| -> Vec<(String, String)> { rows(&sofa, now).into_iter().map(|(_, when, day)| (when, day)).collect() };
        let before = { let at = local(midnight - 30 * 60 * MINUTE); format!("{} {} {}", time::WEEKDAYS[at.weekday as usize], at.day, time::MONTHS[at.month as usize - 1]) };
        let row = |when: &str, day: &str| (when.to_owned(), day.to_owned());
        assert_eq!(vec![row("12:00", "Today"), row("00:00", ""), row("23:59", "Yesterday"), row("00:00", ""), row("23:59", &before)], days(noon + MINUTE));
        // One minute changes the day.
        assert_eq!(["Today", "Yesterday"], [midnight - MINUTE, midnight].map(|now| days(now)[2].1.clone()).each_ref().map(|d| &**d));
        assert_eq!(vec![(String::new(), String::new(), String::new())], rows(&[rested(json!({}))], noon));
    }

    #[test]
    fn a_finished_task_says_what_came_of_it_or_nothing() {
        let at = now();
        let point = |proof: &str, words: &str| json!({ "words": words, "proof": proof, "seen": "" });
        let verdict = |completed: Time, over: bool, points: Value| json!({ "points": points, "say": "", "completedAt": iso(completed), "isOver": over });
        let missing = json!([point("met", "The page is blue"), point("missing", "The logout works"), point("missing", "The tests pass")]);
        let proof = "The page is blue.";
        for (more, result) in [
            (json!({ "proof": proof, "said": "Done." }), proof),
            (json!({ "said": "Now I run the tests." }), ""),
            (json!({}), ""),
            (json!({ "proof": proof, "verdict": verdict(at, false, missing.clone()) }), "Not done: The logout works, The tests pass"),
            (json!({ "proof": proof, "verdict": verdict(at, true, missing.clone()) }), proof),
            (json!({ "proof": proof, "verdict": verdict(at - MINUTE, false, missing) }), proof),
            (json!({ "proof": proof, "verdict": verdict(at, false, json!([point("open", "The tests pass")])) }), proof),
        ] {
            let mut more = more;
            more["completedAt"] = json!(iso(at));
            assert_eq!(result, rows(&[rested(more.clone())], at)[0].0, "{more}");
        }
    }

    #[test]
    fn what_an_early_step_found_is_not_what_came_of_the_task() {
        use classroom_core::{FakeClock, SessionReport, SessionStore, StepState, Todo, TodoStep};
        let step = |words: &str, state: StepState, found: Option<&str>| TodoStep { words: words.into(), state: Some(state), found: found.map(Into::into), ..Default::default() };
        for (last, result) in [(step("Fix it", StepState::Done, None), ""), (step("Fix it", StepState::Next, None), ""), (step("Fix it", StepState::Done, Some("Login works")), "Login works")] {
            let clock = Arc::new(FakeClock::new(now()));
            let store = SessionStore::new(clock.clone());
            let steps = vec![step("Find the bug", StepState::Done, Some("Nobody can log in")), last];
            for report in [
                SessionReport { status: Some(SessionStatus::Working), task: Some("Fix the login".into()), ..Default::default() },
                SessionReport { status: Some(SessionStatus::Working), todo: Some(Todo { all: true, steps, ..Default::default() }), ..Default::default() },
                SessionReport { status: Some(SessionStatus::Finished), said: Some("Done.".into()), ..Default::default() },
            ] {
                clock.add(SECOND);
                store.apply(&SessionReport { sent_at: classroom_core::Clock::now(&*clock), machine: "pc".into(), session_id: "a".into(), ..report });
            }
            store.dismiss("a");
            assert_eq!(result, rows(&store.look().sofa, classroom_core::Clock::now(&*clock))[0].0);
        }
    }

    #[test]
    fn what_came_of_it_is_still_there_after_the_sofa_and_a_restart() {
        use classroom_core::{FakeClock, SessionReport, SessionStore, StepState, Todo, TodoStep};
        let clock = Arc::new(FakeClock::new(now()));
        let store = SessionStore::new(clock.clone());
        let tell = |id: &str, report: SessionReport| {
            clock.add(SECOND);
            store.apply(&SessionReport { sent_at: classroom_core::Clock::now(&*clock), machine: "pc".into(), session_id: id.into(), ..report })
        };
        let list = || Todo { all: true, steps: vec![TodoStep { words: "Read the code".into(), state: Some(StepState::Done), found: Some("3 old links".into()), ..Default::default() }], ..Default::default() };
        for (id, proof) in [("old", None), ("found", None), ("long", Some("é tests pass ".repeat(500)))] {
            tell(id, SessionReport { status: Some(SessionStatus::Working), task: Some("Fix it".into()), ..Default::default() });
            tell(id, SessionReport { status: Some(SessionStatus::Working), todo: Some(list()), ..Default::default() });
            tell(id, SessionReport { status: Some(SessionStatus::Finished), said: Some("Done.".into()), proof, ..Default::default() });
            if id == "old" {
                // What it found was for another task.
                tell(id, SessionReport { status: Some(SessionStatus::Working), task: Some("Write the letter".into()), ..Default::default() });
                tell(id, SessionReport { status: Some(SessionStatus::Finished), said: Some("Done.".into()), ..Default::default() });
            }
            store.dismiss(id);
        }
        let again = SessionStore::new(clock.clone());
        again.load(&store.save());
        let now = classroom_core::Clock::now(&*clock) + 60 * MINUTE;
        for store in [&store, &again] {
            let look = store.look();
            let sent = serde_json::to_string(&RoomState::new(&look, Vec::new(), String::new())).unwrap();
            let rows = rows(&serde_json::from_str::<RoomState>(&sent).unwrap().look().sofa, now);
            assert_eq!(3, rows.len());
            assert!(rows[0].0.starts_with("é tests pass") && rows[0].0.chars().count() <= 320, "{}", rows[0].0);
            assert_eq!(("3 old links", ""), (&*rows[1].0, &*rows[2].0));
        }
    }

    #[test]
    fn whoever_is_cut_off_for_three_minutes_is_offline() {
        use SessionStatus::{Finished, NeedsYou, Working};
        let page_of = |status: SessionStatus, minutes: i64, away: bool, agents: Value| {
            let at = iso(now() - minutes * MINUTE);
            page(&json!({ "tables": [{ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "lastSentAt": at, "completedAt": at, "t3Environment": "far", "agents": agents }],
                "computers": [{ "id": "far", "away": away }] }))
        };
        let status = |page: &mut Page| { page.select(Shown::Session("a".into(), None)); let card = said(page)["card"].clone(); (card["status"].as_str().unwrap().to_owned(), card["heard"].as_str().unwrap_or_default().to_owned()) };
        let is = |status: &str, heard: &str| (status.to_owned(), heard.to_owned());
        assert_eq!(is("Working", "Last news 2 min ago"), status(&mut page_of(Working, 2, true, json!([]))));
        assert_eq!(is("Offline", "Last news 4 min ago"), status(&mut page_of(Working, 4, true, json!([]))));
        assert_eq!(is("Working", ""), status(&mut page_of(Working, 9, false, json!([]))), "a long step on a computer that answers");
        assert_eq!(is("No signal", "Last news 20 min ago"), status(&mut page_of(Working, 20, false, json!([]))));
        // What waits for the person stays, and whoever is done is done.
        assert_eq!("Needs you", status(&mut page_of(NeedsYou, 9, true, json!([]))).0);
        assert_eq!("Finished", status(&mut page_of(Finished, 9, true, json!([]))).0);
        // Its agents worked: that is not "Finished", and they do not go on either.
        let at = iso(now() - 9 * MINUTE);
        let mut led = page_of(Finished, 9, true, json!([{ "id": "x", "at": at }]));
        assert_eq!("Offline", status(&mut led).0);
        assert_eq!(0, led.find("a").unwrap().crew(now()).count());
        // So does its own card: an agent is where its Claude is.
        let agent_of = |status: SessionStatus, minutes: i64, away: bool, more: Value| {
            let at = iso(now() - minutes * MINUTE);
            let mut boss = json!({ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "lastSentAt": at, "t3Environment": "far", "agents": [{ "id": "x", "at": at }] });
            boss.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let aide = json!({ "sessionId": "x", "status": serde_json::to_value(Working).unwrap(), "activity": "Bash: ls", "firstSeen": at, "lastSeen": at, "lastSentAt": at });
            let mut page = page(&json!({ "monitoring": true, "tables": [boss], "aides": [aide], "computers": [{ "id": "far", "away": away }] }));
            page.select(Shown::Session("a".into(), Some("x".into())));
            let card = said(&mut page)["card"].clone();
            (card["status"].as_str().unwrap().to_owned(), card["insight"]["head"].as_str().unwrap_or_default().to_owned())
        };
        assert_eq!(is("Working", ""), agent_of(Working, 1, true, json!({})));
        assert_eq!(is("Offline", "No news from it"), agent_of(Working, 9, true, json!({})));
        assert_eq!(is("No signal", "No news from it"), agent_of(Working, 20, false, json!({})));
        assert_eq!("Gone", agent_of(Working, 9, false, json!({ "lastBeat": iso(now() - 9 * MINUTE) })).0);
        // The helper itself is silent: the same for everybody here, until the next news.
        let mut here = page_of(Working, 0, false, json!([]));
        assert_eq!("Working", status(&mut here).0);
        here.offline();
        assert_eq!(is("Offline", "Last news 3 min ago"), status(&mut here));
        assert!(!here.header.summary.contains("working"), "{}", here.header.summary);
        let at = iso(now());
        assert!(here.set_state(json!({ "tables": [{ "sessionId": "a", "status": serde_json::to_value(Working).unwrap(), "firstSeen": at, "lastSeen": at }] }).to_string().as_bytes()));
        assert_eq!("Working", status(&mut here).0);
    }

    #[test]
    fn the_card_and_the_label_call_it_the_same() {
        let at = iso(now() - MINUTE);
        let verdict = json!({ "completedAt": at, "points": [{ "words": "It is tested", "proof": "missing" }] });
        let of = |status: SessionStatus, more: Value| {
            let mut one = json!({ "sessionId": "a", "status": serde_json::to_value(status).unwrap(), "firstSeen": at, "lastSeen": at, "lastSentAt": at, "completedAt": at, "verdict": verdict });
            one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let mut page = page(&json!({ "tables": [one] }));
            page.select(Shown::Session("a".into(), None));
            let (card, one) = (said(&mut page)["card"]["status"].clone(), page.find("a").unwrap().clone());
            (card, if one.pull_for_you(now()).is_some() { "PR for you".to_owned() } else { classroom_scene::label::says(&one, now()) })
        };
        let long_ago = iso(now() - 9 * MINUTE);
        let asks = json!({ "lastBeat": long_ago, "lastSeen": long_ago, "questions": [{ "at": at, "activity": "Which one?", "reply": true }] });
        for (status, more, words) in [(SessionStatus::Finished, json!({}), "Not done"), (SessionStatus::Idle, json!({}), "Idle"),
            (SessionStatus::Finished, json!({ "pull": { "link": "", "waits": true } }), "PR for you"), (SessionStatus::NeedsYou, asks, "Gone")] {
            assert_eq!((json!(words), words.to_owned()), of(status, more));
        }
    }

    #[test]
    fn the_open_card_says_offline_within_a_second() {
        let at = now() - OFFLINE_AFTER + 1500;
        let mut page = page(&json!({ "tables": [{ "sessionId": "a", "status": "Working", "firstSeen": iso(at), "lastSeen": iso(at), "lastSentAt": iso(at), "t3Environment": "far" }],
            "computers": [{ "id": "far", "away": true }] }));
        page.resize(300, 200, 1.0);
        page.select(Shown::Session("a".into(), None));
        assert_eq!("Working", said(&mut page)["card"]["status"]);
        std::thread::sleep(std::time::Duration::from_millis(1700));
        page.draw();
        assert_eq!("Offline", said(&mut page)["card"]["status"]);
    }

    #[test]
    fn nobody_is_lost_without_news() {
        let (at, beat) = (now() - MINUTE, now() - 90 * SECOND);
        let session = |id: &str, beat| json!({ "sessionId": id, "status": serde_json::to_value(SessionStatus::Working).unwrap(), "lastSeen": iso(at.min(beat)), "lastBeat": iso(beat) });
        let mut page = Page::new();
        assert!(page.set_state(json!({ "tables": [session("a", beat), session("b", beat - 5 * MINUTE)] }).to_string().as_bytes()));
        let status = |key: &str| page.find(key).unwrap().status_at(now() + 10 * MINUTE);
        assert_eq!((SessionStatus::Working, SessionStatus::Gone), (status("a"), status("b")));
    }

    #[test]
    fn a_window_that_changes_its_size_often_keeps_its_memory() {
        let mut page = page(&json!({}));
        page.resize(1600, 800, 1.0);
        let first = page.pixels.capacity();
        for step in 0..120 {
            page.resize(1100 + step * 7 % 500, 700 + step * 11 % 100, 1.0);
            page.draw();
            assert_eq!((page.width * page.height) as usize, page.pixels().len());
            assert_eq!(first, page.pixels.capacity());
        }
        // A small one gives it back.
        page.resize(300, 200, 1.0);
        assert!(page.pixels.capacity() < first / 4);
    }

    #[test]
    fn takes_anything() {
        let mut page = Page::new();
        for bad in ["", "null", "[]", "{", "{\"tables\":3}", "{\"tables\":[{\"status\":\"?\"}]}", "{\"names\":null}", "\u{0}"] {
            page.set_state(bad.as_bytes());
            page.command(bad.as_bytes());
        }
        page.resize(0, 0, f64::NAN);
        page.draw();
        page.resize(300, 200, 1.0);
        let long = "\u{202E}<img src=x onerror=alert(1)>\u{1F600}\u{5D0}\0".repeat(300);
        let one = |id: usize| json!({ "sessionId": format!("s{}", id % 5), "folder": long, "accountName": long, "accountId": format!("{}", id % 2), "task": long, "action": long,
            "context": i64::MAX, "contextSize": -1, "startedAt": iso(time::MIN), "completedAt": iso(time::MAX), "lastSeen": iso(time::MAX), "lastSentAt": iso(time::MIN),
            "agents": [{ "id": "x" }, null, { "id": "x" }],
            "plan": { "todo": [{ "words": long, "state": "now", "from": iso(time::MIN) },
                { "state": "done", "from": iso(time::MAX), "until": iso(time::MIN) }] }, "docs": [{ "path": long }, null] });
        let all: Vec<Value> = (0..9).map(one).collect();
        for (tables, sofa) in [(&all[..], &all[..]), (&all[..2], &all[2..]), (&[], &all[..])] {
            page.set_state(json!({ "tables": tables, "sofa": sofa, "kept": ["s1", "s1", "none"], "order": [long], "names": { "s2": long },
                "theme": long, "monitoring": true }).to_string().as_bytes());
            for key in ["s0", "s1", "s2", "none"] {
                page.command(json!({ "do": "select", "key": key }).to_string().as_bytes());
                page.command(br#"{"do":"more"}"#);
                page.draw();
                page.take();
            }
            page.wheel(Point::new(f64::NAN, 1e300), f64::INFINITY);
            page.moved(Point::new(f64::NAN, -1e300));
            page.set_covered(f64::NAN, 1e9, f64::NAN);
            page.draw();
            page.set_covered(0.0, 0.0, 1e9);
        }
    }
}
