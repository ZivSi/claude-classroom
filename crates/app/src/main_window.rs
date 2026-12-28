//! The only window: the scene fills it, and the header and cards float on top.

mod details;
mod middle;
mod monitor;

use crate::services::app_settings::AppSettings;
use crate::services::hub_server::HubServer;
use crate::services::notifier::Notifier;
use crate::services::persistence::{load_sessions, Saver};
use crate::services::{connect, demo_data, links, lock, net};
use crate::ui::cards::{Cards, Done, Layer};
use crate::ui::field;
use crate::ui::node::*;
use crate::ui::window::{open_folder, App, Area, Cursor, Event, HeldButton, Key, MouseButton, Waker, Window};
use classroom_core::time::{local, now};
use classroom_core::{AskDesk, NextStep, Progress, Productive, PromptDesk, Session, SessionStatus, SessionStore, StatusChange, SystemClock, Timeline, MINUTE};
use classroom_gfx::{Brush, Color, Point, Rect, Size, Surface, Weight};
use classroom_note::Notes;
use classroom_scene::figure::FigureTheme;
use classroom_scene::scene_view::{SceneCursor, SceneEvent, SceneView};
use classroom_scene::{night, together};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use details::Shown;

const PROBLEM: Color = Color::hex("#B3261E");
/// Faster than the screen shows anyway.
const SHORTEST_FRAME: Duration = Duration::from_millis(15);
/// While the person works in another window and only sees this one beside it. News still shows at once.
const ASIDE_FRAME: Duration = Duration::from_millis(125);
/// At most one update in this time, however many reports arrive.
const GATHER: Duration = Duration::from_millis(80);

/// What a click on a control means.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    WholeRoom,
    ShowTimeline,
    ShowSettings,
    ShowConnect,
    CloseCard,
    Select(Option<String>),
    Answer(String, bool),
    OpenInT3(String),
    OpenDoc(String),
    CloseDoc,
    /// The technical rows of the details card.
    More,
    /// What was written for this session.
    SendPrompt(String),
    /// The session of the card goes on after an error.
    Resume,
    Remove(String),
    ToSofa(String),
    ClearSofa,
    Hours(i64),
    Theme(FigureTheme),
    GhostMinutes(usize),
    Evenings,
    Monitoring,
    Suggestions,
    AboutSuggestions,
    AboutReminder,
    NextStep,
    /// Picks this message that makes a Claude work better or lets it go, or shows the names of all of them.
    Boost(&'static str),
    AllBoosts,
    /// All that are picked, as one message.
    SendBoosts(String),
    /// The sentence of a step.
    Why((String, usize)),
    /// The steps above or below those in view.
    Fold { is_later: bool },
    NotifyNeedsYou,
    NotifyFinished,
    SaveName,
    /// Opens the line for a question by the way, and sends what stands there.
    ByTheWay,
    AskIt,
    OwnName,
    Answers,
    /// Whether the command for another computer is for Windows.
    ForWindows(bool),
    ConnectHere,
    Copy(String),
    OpenFolder(PathBuf),
}

/// What other threads have to tell.
#[derive(Default)]
struct News {
    changed: AtomicBool,
    statuses: Mutex<Vec<StatusChange>>,
    refusal: Mutex<Option<String>>,
    /// How connecting this computer went.
    connected: Mutex<Option<Result<String, String>>>,
    /// The person clicked the note of this session, or on "and 2 more".
    noticed: Mutex<Option<Option<String>>>,
}

#[derive(Clone, PartialEq, Default)]
struct HeaderText {
    summary: String,
    problem: String,
    moved: bool,
    narrow: bool,
    /// The summary has the whole width below the buttons, because it does not fit beside them.
    below: bool,
    /// Without the words of the switches.
    small: bool,
    /// Even the name of the app is too long, or has no place at all.
    tiny: bool,
    nameless: bool,
    monitoring: bool,
    suggests: bool,
    next: NextStep,
    dark: bool,
    /// Around a spotlight, by day.
    dim: bool,
    floor: Color,
}

pub struct MainWindow {
    store: Arc<SessionStore>,
    desk: Arc<AskDesk>,
    prompts: Arc<PromptDesk>,
    timeline: Timeline,
    settings: AppSettings,
    demo: bool,
    busy: bool,
    news: Arc<News>,
    waker: Waker,
    scene: SceneView,
    surface: Surface,
    cards: Cards,
    size: Size,
    machine: String,

    header: HeaderText,
    summary: String,
    problem: String,
    refusal: Option<(String, Instant)>,
    timeline_hours: i64,
    /// The teacher offers to say how much got done.
    offers: bool,
    notifier: Option<Notifier>,
    /// Says who waits, in a window of its own that stays.
    notes: Notes,
    selected: Option<String>,
    shown: Option<Shown>,
    /// Who gets a new name, and what was written so far.
    naming: Option<(String, field::Shared)>,
    /// The line for a question by the way.
    asking: Option<field::Shared>,
    /// Whose chat was opened last, and when.
    opening: Option<(String, Instant)>,
    /// Sessions that work as agents of others.
    helpers: Vec<Arc<Session>>,
    /// The subagent whose card is open, and the file that is shown on it.
    agent: Option<String>,
    doc: Option<String>,
    ghosts: bool,
    more: bool,
    /// Which steps are open on the card, and when their times are renewed.
    opened: monitor::Opened,
    steps_at: Option<Instant>,
    /// While advanced monitoring is on.
    productive: Option<Productive>,
    /// What the person has written but not sent, by session.
    drafts: HashMap<String, field::Shared>,
    /// Sessions with a prompt on its way, until they are seen to have it.
    sent: HashMap<String, details::Sent>,
    /// Where an input method was told to be.
    caret: Option<Point>,
    /// Finished tasks, and whether the card lists them all.
    resting: Vec<Arc<Session>>,
    lists_finished: bool,
    /// The "?" beside the reminder in the settings was pressed.
    explains_reminder: bool,
    listed: String,
    connect_answers: bool,
    connect_windows: bool,
    connecting: bool,
    connected: Option<Result<String, String>>,
    /// The question that was answered too late.
    late: Option<String>,

    /// The mouse was pressed on the room, which gets all of its moves until it is let go.
    holds_room: bool,
    held: HeldButton,
    in_room: bool,
    minimized: bool,
    covered: bool,
    /// The person works in another window.
    aside: bool,
    /// The mouse is somewhere on this window.
    pointed: bool,
    dirty: bool,
    drawn: Option<Instant>,

    second_at: Instant,
    refresh_at: Option<Instant>,
    refreshed: Instant,
    frame_at: Option<Instant>,
    cover_at: Instant,
    demo_at: Option<Instant>,
    demo_step: usize,
    hub: Option<HubServer>,
    hub_at: Option<Instant>,
    saver: Saver,
    save_at: Instant,
    wake_at: Instant,
    closed: bool,
}

impl MainWindow {
    pub fn new(window: &mut Window, demo: bool, busy: bool) -> Self {
        let settings = AppSettings::load();
        let store = Arc::new(SessionStore::new(Arc::new(SystemClock)));
        let desk = Arc::new(AskDesk::new(store.clone(), Arc::new(SystemClock)));
        let prompts = Arc::new(PromptDesk::new(Arc::new(SystemClock)));
        let mut timeline = Timeline::new();
        if demo {
            demo_data::fill(&store, busy);
            if !busy {
                demo_data::ask(desk.clone());
            }
            demo_data::fill_timeline(&mut timeline, &store);
            together::set_lively(true);
            demo_data::step(&store, 0, busy);
            demo_data::answer_prompts(prompts.clone(), store.clone());
        }

        let (news, waker) = (Arc::new(News::default()), window.waker());
        let changed = || {
            let (news, waker) = (news.clone(), waker.clone());
            Box::new(move || {
                news.changed.store(true, Ordering::Release);
                waker.wake();
            })
        };
        store.on_changed(changed());
        desk.on_changed(changed());
        prompts.on_changed(changed());
        store.on_status_changed({
            let (news, waker) = (news.clone(), waker.clone());
            Box::new(move |change| {
                lock(&news.statuses).push(change.clone());
                waker.wake();
            })
        });

        let notes = Notes::new((!demo).then(AppSettings::notes_file), {
            let (news, waker) = (news.clone(), waker.clone());
            Box::new(move |key| {
                *lock(&news.noticed) = Some(key.map(str::to_owned));
                waker.wake();
            })
        });
        let mut scene = SceneView::new();
        scene.has_evenings = settings.evenings;
        scene.set_characters(FigureTheme::parse(&settings.theme).unwrap_or_default());
        let start = Instant::now();
        let mut this = MainWindow {
            store, desk, prompts, timeline, settings, demo, busy, news, waker, scene, surface: Surface::new(), cards: Cards::new(), size: Size::new(1280.0, 800.0), machine: net::machine_name(),
            header: HeaderText::default(), summary: String::new(), problem: String::new(), refusal: None, timeline_hours: 4, offers: false, notifier: Some(Notifier::new(window.handle())), notes,
            selected: None, shown: None, naming: None, asking: None, opening: None, helpers: Vec::new(), agent: None, doc: None, ghosts: false, more: false, opened: Default::default(), steps_at: None, productive: None,
            drafts: HashMap::new(), sent: HashMap::new(), caret: None, resting: Vec::new(), lists_finished: false, explains_reminder: false, listed: String::new(), connect_answers: false, connect_windows: true, connecting: false, connected: None,
            late: None, holds_room: false, held: HeldButton::default(), in_room: false, minimized: false, covered: false, aside: false, pointed: false, dirty: true, drawn: None, second_at: start,
            refresh_at: None, refreshed: start, frame_at: None, cover_at: start, demo_at: demo.then(|| start + Duration::from_secs(3)), demo_step: 0, hub: None, hub_at: (!demo).then_some(start),
            saver: Saver::new(), save_at: start + Duration::from_secs(3), wake_at: start + Duration::from_secs(60), closed: false,
        };
        this.use_ghost_minutes();
        this.resize(window);
        this.scene.update_light();
        this.match_productive();
        this.refresh();
        this
    }

    fn resize(&mut self, window: &Window) {
        let ((width, height), scale) = (window.size(), window.scale());
        if width == 0 || height == 0 {
            return;
        }
        self.size = Size::new(width as f64 / scale, height as f64 / scale);
        self.scene.resize(self.size, scale);
        self.cards.resize(self.size, scale);
        self.set_room(self.cards.is_open(Layer::Details));
        self.dirty = true;
    }

    fn use_ghost_minutes(&mut self) {
        let stay = (self.settings.ghost_minutes > 0).then(|| self.settings.ghost_minutes * MINUTE);
        self.store.set_ghosts_stay_for(stay);
        self.scene.ghosts_stay_for = stay;
    }

    /// Shows why a computer is not accepted, for a minute after its last attempt.
    fn show_refusal(&mut self, text: String) {
        self.problem.clone_from(&text);
        self.refusal = Some((text, Instant::now()));
    }

    fn start_hub(&mut self) {
        let (news, waker) = (self.news.clone(), self.waker.clone());
        let refused = Box::new(move |text: String| {
            *lock(&news.refusal) = Some(text);
            waker.wake();
        });
        match HubServer::start(self.store.clone(), self.desk.clone(), self.prompts.clone(), &self.settings, refused) {
            Ok(hub) => {
                // Waiting sessions send nothing until they are answered, so remember them between runs. Only the copy of
                // the app that receives reports may touch that file.
                load_sessions(&self.store, &mut self.timeline);
                (self.hub, self.hub_at) = (Some(hub), None);
                self.problem = self.settings.problem().to_owned();
                connect::wake_reporter();
            }
            Err(_) => {
                self.problem = format!("Port {} cannot be used, so no sessions can be received. Is Claude Classroom already open? Trying again.", self.settings.port);
                self.hub_at = Some(Instant::now() + Duration::from_secs(5));
            }
        }
        self.update_header();
    }

    fn refresh(&mut self) {
        self.refreshed = Instant::now();
        let look = self.store.look();
        self.resting = look.sofa;
        self.helpers = look.helpers;
        if self.refusal.as_ref().is_some_and(|(text, at)| *text == self.problem && at.elapsed() > Duration::from_secs(60)) {
            self.problem.clear();
            self.refusal = None;
        }
        let now = now();
        self.timeline.note(look.tables.iter().chain(self.resting.iter().filter(|s| s.ended_at.is_none())), now);
        if self.cards.is_open(Layer::Timeline) {
            self.fill_timeline();
        }
        self.dirty |= self.scene.update_light();
        self.scene.table_order = self.store.table_order();
        self.scene.set_sessions(&look.tables, &self.resting, &look.kept);
        // Also for whoever gets up soon.
        self.ghosts = look.tables.iter().any(|s| s.status_at(now) == SessionStatus::Gone || s.failure().is_some());
        let offers = look.tables.iter().filter(|s| s.status_at(now) == SessionStatus::Failed).map(|s| (s.key().to_owned(), self.offer(s))).collect();
        self.scene.set_offers(offers);
        // Its card must not open again by itself if it returns.
        if self.selected.as_ref().is_some_and(|key| look.tables.iter().chain(&self.resting).chain(&self.helpers).all(|s| s.key() != key)) {
            self.selected = None;
            self.scene.selected_key = None;
        }
        self.match_answers();
        self.find_next(&look.tables, now);
        // Before the saved sessions are there, nobody waits, and it would forget what was put away.
        if self.demo || self.hub.is_some() {
            let waiting = if self.settings.notify_needs_you { &look.tables[..] } else { &[] };
            self.notes.show(waiting, self.scene.characters(), now);
        }
        self.settle_prompts(&look.tables, now);
        let empty = look.tables.is_empty() && self.resting.is_empty();
        if empty != self.cards.is_open(Layer::Empty) {
            if empty {
                self.show_empty_room();
            } else {
                self.cards.set(Layer::Empty, None, false);
            }
        }
        let count = |status| look.tables.iter().filter(|s| s.status_at(now) == status).count();
        let today = local(now).day_number;
        // Somebody who finished yesterday can still sit at the table.
        let sitting = look.tables.iter().filter(|s| s.status_at(now) == SessionStatus::Finished);
        let finished = sitting.chain(&self.resting).filter(|s| s.completed_at.is_some_and(|at| local(at).day_number == today)).count();
        let counts = [(count(SessionStatus::Working), "working"), (count(SessionStatus::NeedsYou), "waiting for you"), (count(SessionStatus::Failed), "stopped"), (finished, "finished today")];
        let parts = self.demo.then(|| "Demo data".to_owned()).into_iter().chain(counts.iter().filter(|c| c.0 > 0).map(|(n, what)| format!("{n} {what}")));
        self.summary = parts.collect::<Vec<_>>().join("  ·  ");
        self.update_header();
        self.scene.set_has_teacher(self.productive.is_some());
        if self.lists_finished {
            self.scene.teacher = self.teacher(&look.tables, None, now);
            self.show_finished();
        } else {
            let mut session = look.tables.iter().chain(&self.resting).chain(&self.helpers).find(|s| Some(s.key()) == self.selected.as_deref()).cloned();
            // An agent that is done merges into its session, and its card leaves with it. A file that somebody reads stays.
            if let (Some(id), Some(s), None) = (&self.agent, &session, &self.doc) {
                if !s.crew(now).any(|a| a.id == *id) {
                    self.agent = None;
                    // The person stays with the session.
                    if self.productive.is_none() {
                        (self.selected, self.scene.selected_key, session) = (None, None, None);
                    }
                }
            }
            self.scene.teacher = self.teacher(&look.tables, session.as_deref(), now);
            self.show_details(session);
        }
    }

    fn notify(&self, change: &StatusChange) {
        let (s, Some(notifier)) = (&change.session, &self.notifier) else { return };
        let or_account = |text: &str| if text.is_empty() { s.account_name.clone() } else { text.to_owned() };
        // Whoever waits has a note that stays.
        if s.status == SessionStatus::Finished && change.before.is_some() && self.settings.notify_finished {
            notifier.show(&format!("{} is finished", s.name()), &or_account(&s.task));
        }
    }

    fn select(&mut self, key: Option<String>, agent: Option<String>) {
        // An agent that is a session of its own has a card of its own.
        let (key, agent) = match agent {
            Some(id) if self.helpers.iter().any(|s| s.key() == id) => (Some(id), None),
            agent => (key, agent),
        };
        if self.shown.as_ref().is_some_and(|s| key.as_deref() != Some(s.session.key())) {
            self.leave();
        }
        (self.agent, self.doc, self.more, self.naming, self.opened) = (agent, None, false, None, Default::default());
        if self.selected != key {
            self.asking = None;
        }
        // Whoever comes back to it may write again. A click on the one in view is no way back.
        if let Some(key) = key.as_ref().filter(|k| self.selected.as_ref() != Some(k) && self.prompts.progress(k) == Some(Progress::Started)) {
            self.prompts.forget(key);
        }
        self.productive.iter_mut().for_each(Productive::stay);
        self.lists_finished = false;
        self.scene.selected_key.clone_from(&key);
        self.selected = key;
        self.refresh();
    }

    /// The header stands in the room, so its colours follow the light there.
    fn update_header(&mut self) {
        // A narrow window needs the space for the summary.
        // "Next step" and the second switch
        let more = if self.settings.monitoring { 200.0 } else { 0.0 };
        let new = HeaderText {
            summary: self.summary.clone(), problem: self.problem.clone(), moved: self.scene.is_moved(),
            narrow: self.size.w < 860.0, below: self.size.w < 980.0 + more * 1.95, small: self.size.w < if more > 0.0 { 1210.0 } else { 1180.0 },
            tiny: self.size.w < 690.0 + more, nameless: self.size.w < 600.0 + more,
            monitoring: self.settings.monitoring, suggests: self.settings.suggestions, next: self.how_next(), dark: night::is_dark(), dim: night::is_dim(), floor: night::floor(),
        };
        if new == self.header && self.cards.is_open(Layer::Header) {
            return;
        }
        let on_floor = |day, dim, at_night| if new.dark { Color::hex(at_night) } else if new.dim { dim } else { day };
        let mut buttons = Vec::new();
        buttons.push(button("Timeline", Act::ShowTimeline));
        buttons.extend(Self::monitor_buttons(new.monitoring, new.suggests, new.next, new.small));
        buttons.push(button("Settings", Act::ShowSettings));
        buttons.push(button("Connect", Act::ShowConnect));
        // Always there and faint while it has nothing to do, so that the others never move.
        let ink = if new.moved { INK } else { Color::hex("#C9A3B5") };
        let words = text(if new.narrow { "Room" } else { "Whole room" }, 13.0, ink, Weight::SemiBold);
        buttons.push(button_with(words, PLAIN, Edges::both(14.0, 7.0), Act::WholeRoom).tip("Show the whole room. Or double-click on the floor"));
        let name = if new.nameless { "" } else if new.tiny { "Classroom" } else { "Claude Classroom" };
        let height = if new.narrow { 17.0 } else { 24.0 };
        let title = text(name, height, on_floor(INK, INK, "#FFFFFF"), Weight::Bold);
        let mut problem = None;
        let mut texts = Vec::new();
        if !new.summary.is_empty() || new.problem.is_empty() {
            texts.push(text(&new.summary, 14.0, on_floor(MUTED, INK, "#F6DCE8"), Weight::Regular));
        }
        if !new.problem.is_empty() {
            // The room is behind it, so it brings its own ground.
            let words = text(&new.problem, 13.0, on_floor(PROBLEM, Color::hex("#8C1712"), "#FFB9AE"), Weight::SemiBold);
            let words = frame(words, new.floor, None, 8.0, Edges::both(8.0, 2.0));
            if new.monitoring {
                problem = Some(words);
            } else {
                texts.push(words.margin(Edges::new(-8.0, 0.0, 0.0, 0.0)).side(Side::Left));
            }
        }
        let dark_changed = new.dark != self.header.dark;
        self.header = new;
        let buttons = |gap| row(gap, buttons).upright(Side::Left);
        let gap = if self.header.nameless && self.header.monitoring { 3.0 } else if self.header.narrow { 6.0 } else if self.header.small { 8.0 } else if self.header.monitoring { 10.0 } else { 14.0 };
        let header = if self.header.below {
            column(4.0, [dock(buttons(gap), title)].into_iter().chain(texts).collect())
        } else {
            dock(buttons(gap), column(2.0, [title].into_iter().chain(texts).collect()).upright(Side::Left))
        };
        self.cards.set(Layer::Header, Some(header), true);
        if problem.is_some() || self.cards.is_open(Layer::Problem) {
            self.cards.set(Layer::Problem, problem, true);
        }
        self.set_room(self.cards.is_open(Layer::Details));
        if dark_changed && self.cards.is_open(Layer::Empty) {
            self.show_empty_room();
        }
    }

    fn act(&mut self, window: &mut Window, act: Act, layer: Layer, id: u32) {
        match act {
            Act::WholeRoom => {
                self.scene.show_all();
                self.update_header();
            }
            Act::ShowTimeline => self.show_timeline(),
            Act::ShowSettings => self.show_settings(),
            Act::ShowConnect => self.show_connect(),
            Act::CloseCard => {
                self.cards.set(layer, None, false);
                self.refresh(); // The way to the next one has waited for that.
            }
            Act::Select(key) => self.select(key, None),
            Act::Answer(id, allow) => self.answer(&id, allow),
            Act::OpenInT3(key) => self.open_in_t3(&key),
            Act::More => {
                self.more = !self.more;
                self.refresh();
            }
            Act::SendPrompt(key) => self.send_prompt(&key),
            Act::SaveName => self.save_name(),
            Act::ByTheWay => self.start_asking(),
            Act::AskIt => self.ask(),
            Act::OwnName => {
                if let Some((_, editor)) = &self.naming {
                    let mut editor = editor.borrow_mut();
                    editor.key(Key::A, true, false);
                    editor.erase();
                }
                self.save_name();
            }
            Act::Resume => {
                if let Some(session) = self.shown.as_ref().map(|s| s.session.clone()) {
                    self.resume(&session);
                }
            }
            Act::OpenDoc(path) => {
                self.doc = Some(path);
                self.refresh();
            }
            Act::CloseDoc => {
                self.doc = None;
                self.refresh();
            }
            Act::Remove(key) => {
                self.store.remove(&key);
                self.select(None, None);
            }
            Act::ToSofa(key) => {
                self.send_to_sofa(&key);
                self.go_on_from(&key);
            }
            Act::ClearSofa => {
                self.store.clear_sofa();
                self.select(None, None);
            }
            Act::Hours(hours) => {
                self.timeline_hours = hours;
                self.show_timeline();
            }
            Act::Theme(theme) => {
                self.scene.set_characters(theme);
                self.settings.theme = theme.name().to_owned();
                self.settings.save();
                self.refresh();
                self.show_settings();
            }
            Act::GhostMinutes(i) => {
                if let Some((minutes, _)) = self.stays().get(i) {
                    self.settings.ghost_minutes = *minutes;
                    self.settings.save();
                    self.use_ghost_minutes();
                    self.refresh();
                    self.show_settings();
                }
            }
            Act::Evenings => {
                self.settings.evenings = !self.settings.evenings;
                self.scene.has_evenings = self.settings.evenings;
                self.scene.update_light();
                self.update_header();
                self.saved_setting();
            }
            Act::Monitoring => self.turn_monitoring(),
            Act::Suggestions => self.turn_suggestions(),
            Act::AboutSuggestions => self.show_about_suggestions(),
            Act::AboutReminder => {
                self.explains_reminder = !self.explains_reminder;
                self.show_settings();
            }
            Act::NextStep => self.next_step(),
            Act::Boost(id) => {
                self.pick_boost(id);
                self.refresh();
            }
            Act::AllBoosts => {
                self.opened.all_boosts = !self.opened.all_boosts;
                self.refresh();
            }
            Act::SendBoosts(text) => self.send_boosts(&text),
            Act::Why(why) => {
                self.opened.turn(why);
                self.refresh();
            }
            Act::Fold { is_later } => {
                self.opened.turn_fold(is_later);
                self.refresh();
            }
            Act::NotifyNeedsYou => {
                self.settings.notify_needs_you = !self.settings.notify_needs_you;
                self.saved_setting();
                self.refresh();
            }
            Act::NotifyFinished => {
                self.settings.notify_finished = !self.settings.notify_finished;
                self.saved_setting();
            }
            Act::Answers => {
                self.connect_answers = !self.connect_answers;
                self.show_connect();
            }
            Act::ForWindows(windows) => {
                self.connect_windows = windows;
                self.show_connect();
            }
            Act::ConnectHere => self.connect_here(),
            Act::Copy(text) => {
                if window.set_clipboard(&text) {
                    self.cards.set_label(layer, id, "Copied");
                }
            }
            Act::OpenFolder(folder) => open_folder(&folder),
        }
    }

    fn saved_setting(&mut self) {
        self.settings.save();
        self.show_settings();
    }

    fn done(&mut self, window: &mut Window, done: Option<Done>) {
        match done {
            Some(Done::Act(act, layer, id)) => self.act(window, act, layer, id),
            Some(Done::Row(key)) => {
                self.cards.set(Layer::Timeline, None, false);
                self.select(Some(key), None);
            }
            Some(Done::Pointed(text)) => self.say_in_timeline(text),
            Some(Done::Copy(text)) => {
                window.set_clipboard(&text);
            }
            Some(Done::Cut(text)) => {
                if window.set_clipboard(&text) {
                    self.cards.erase();
                }
            }
            Some(Done::Paste) => {
                if let Some(text) = window.paste() {
                    self.cards.write(&text);
                }
            }
            None => {}
        }
    }

    /// Its chat in T3 Code is done as well.
    fn send_to_sofa(&mut self, key: &str) {
        if self.store.dismiss(key).is_some() && self.prompts.settle(key) && !self.settings.knows_sofa {
            self.settings.knows_sofa = true;
            self.settings.save();
            self.scene.teach(classroom_core::SOFA_LESSON);
        }
    }

    fn scene_event(&mut self, event: SceneEvent) {
        match event {
            SceneEvent::RemoveClicked(session) => {
                let is_done = session.waits_to_be_seen();
                if is_done {
                    self.send_to_sofa(session.key());
                } else {
                    self.store.remove(session.key());
                }
                if self.selected.as_deref() == Some(session.key()) {
                    if is_done { self.go_on_from(session.key()) } else { self.select(None, None) }
                } else {
                    self.refresh();
                }
            }
            SceneEvent::TeacherClicked if self.offers => self.cheer(),
            SceneEvent::TeacherClicked => self.next_step(),
            SceneEvent::SofaClicked => {
                self.leave();
                (self.selected, self.scene.selected_key, self.shown) = (None, None, None);
                self.lists_finished = true;
                self.listed.clear();
                self.refresh();
            }
            SceneEvent::OfferClicked(session) => self.resume(&session),
            SceneEvent::RenameClicked(session, agent) => {
                // An agent inside of a session is gone in a moment, so the name is for the session.
                let agent = agent.filter(|id| self.helpers.iter().any(|s| s.key() == id));
                self.select(Some(session.key().to_owned()), agent);
                self.start_naming();
            }
            SceneEvent::SessionClicked(session, agent) => {
                if let Some(session) = &session {
                    self.notes.close(session.key());
                }
                self.select(session.map(|s| s.key().to_owned()), agent);
            }
        }
    }

    /// A click on its note. Returns whether T3 Code shows it now.
    fn note_clicked(&mut self, session: Option<Arc<Session>>) -> bool {
        // An error is best looked at here, where it can be resumed.
        let link = session.as_ref().filter(|s| s.status_at(now()) != SessionStatus::Failed).and_then(|s| s.t3_link());
        if let Some(link) = &link {
            links::open_link(link);
        }
        if let Some(session) = &session {
            self.notes.close(session.key());
        }
        self.select(session.map(|s| s.key().to_owned()), None);
        link.is_some()
    }

    fn leave_room(&mut self) {
        if std::mem::take(&mut self.in_room) {
            self.scene.pointer_left();
        }
    }

    fn update_cursor(&mut self, window: &mut Window) {
        let cursor = match self.cards.cursor() {
            Some(cursor) if !self.holds_room => cursor,
            _ if self.in_room || self.holds_room => match self.scene.cursor() {
                SceneCursor::Default => Cursor::Default,
                SceneCursor::Hand => Cursor::Hand,
                SceneCursor::Move => Cursor::SizeAll,
                SceneCursor::Turn => Cursor::SizeWestEast,
            },
            _ => Cursor::Default,
        };
        window.set_cursor(cursor);
    }

    fn draw(&mut self, window: &mut Window) {
        let ((width, height), scale) = (window.size(), window.scale());
        if width == 0 || height == 0 {
            return;
        }
        self.dirty = false;
        let (scene, surface, cards, size) = (&mut self.scene, &mut self.surface, &mut self.cards, self.size);
        let c = surface.begin(width, height, scale);
        scene.draw(c);
        // Keeps the header readable when the room is moved behind it. In the usual view, nothing is there.
        let floor = night::floor();
        // The teacher begins right below.
        let end = cards.top() + if scene.teacher_areas()[0].w > 0.0 { 4.0 } else { 12.0 };
        let stops = [(0.0, floor), (0.72, floor.with_alpha(0xF4)), (1.0, floor.with_alpha(0))];
        c.fill_rect(Brush::linear(&stops, Point::new(0.0, 0.0), Point::new(0.0, 1.0)), Rect::new(0.0, 0.0, size.w, end));
        cards.draw(c);
        window.paint(|pixels, kept| {
            let areas = surface.finish(pixels, kept);
            areas.into_iter().map(|a| Area { x: a.x as i32, y: a.y as i32, width: a.w as i32, height: a.h as i32 }).collect()
        });
    }

    /// Draws if something has changed or moves, and says when to look again.
    fn draw_when_due(&mut self, window: &mut Window) -> Option<Instant> {
        let now = Instant::now();
        self.dirty |= self.cards.dirty || self.scene.needs_draw() || self.frame_at.is_some_and(|at| at <= now) || self.cards.is_due();
        if let (true, Some(drawn)) = (self.dirty, self.drawn) {
            if now < drawn + SHORTEST_FRAME {
                return Some(drawn + SHORTEST_FRAME);
            }
            // Behind other windows there is nobody to see it. Looks at most twice per second.
            if self.cover_at <= now {
                self.covered = window.is_covered();
                self.cover_at = now + Duration::from_millis(450);
            }
            if self.covered {
                return Some(self.cover_at);
            }
        }
        if self.dirty {
            self.draw(window);
            self.follow_caret(window);
            self.drawn = Some(now);
            self.frame_at = self.scene.next_frame().map(|wait| now + wait.max(if self.aside && !self.pointed { ASIDE_FRAME } else { SHORTEST_FRAME }));
            // The view only starts to glide with a picture, and then "Whole room" has something to do.
            if self.scene.is_moved() != self.header.moved {
                self.update_header();
                self.frame_at = Some(now + SHORTEST_FRAME);
            }
        }
        [self.frame_at, self.cards.next()].into_iter().flatten().min()
    }

    /// Tells input methods where the person writes.
    fn follow_caret(&mut self, window: &mut Window) {
        let caret = self.cards.caret();
        if let Some(at) = caret.filter(|_| caret != self.caret) {
            window.set_caret(at);
        }
        self.caret = caret;
    }

    fn save(&mut self, now: bool) {
        if self.hub.is_some() {
            self.saver.save(&self.store, &self.timeline, now);
        }
    }
}

impl App for MainWindow {
    fn event(&mut self, window: &mut Window, event: Event) {
        if self.closed || !self.held.allows(&event) {
            return;
        }
        match event {
            Event::Resized => {
                self.resize(window);
                self.update_header();
            }
            Event::Minimized(minimized) => {
                if minimized && !self.minimized {
                    self.scene.forget_pictures();
                    self.surface = Surface::new();
                    window.forget_picture();
                }
                self.minimized = minimized;
                self.dirty = true;
            }
            Event::Moved { x, y } => {
                let p = Point::new(x, y);
                // While a button is down, it also comes from outside, and no "left" follows.
                self.pointed = Rect::new(0.0, 0.0, self.size.w, self.size.h).contains(p);
                if self.holds_room {
                    self.scene.pointer_moved(p);
                    self.update_header();
                } else {
                    let (covered, done) = self.cards.moved(p);
                    if covered {
                        self.leave_room();
                    } else {
                        self.in_room = true;
                        self.scene.pointer_moved(p);
                    }
                    self.done(window, done);
                }
                self.update_cursor(window);
            }
            Event::Pressed { x, y, button, ctrl, shift } => {
                let p = Point::new(x, y);
                let (covered, done) = if self.holds_room { (false, None) } else { self.cards.press(p, button, shift) };
                if !covered {
                    self.holds_room = true;
                    self.in_room = true;
                    self.scene.pointer_pressed(p, button == MouseButton::Right, ctrl);
                }
                self.done(window, done);
            }
            Event::Released { x, y, button } => {
                let p = Point::new(x, y);
                if self.holds_room {
                    self.holds_room = false;
                    if let Some(event) = self.scene.pointer_released(p, button == MouseButton::Right) {
                        self.scene_event(event);
                    }
                    self.update_header();
                } else {
                    let was_pressing = self.cards.pressing;
                    let done = self.cards.release(p, button);
                    self.done(window, done);
                    // What was held back while the button was down.
                    if was_pressing {
                        self.refresh();
                    }
                }
                self.cards.moved(p);
                self.update_cursor(window);
            }
            Event::Left => {
                self.pointed = false;
                if !self.holds_room {
                    self.leave_room();
                }
                let done = self.cards.left();
                self.done(window, done);
            }
            Event::CaptureLost => {
                self.cards.capture_lost();
                if std::mem::take(&mut self.holds_room) {
                    self.scene.capture_lost();
                }
            }
            Event::Wheel { x, y, by } => {
                let p = Point::new(x, y);
                if !self.cards.wheel(p, by) {
                    self.scene.wheel(p, by);
                    self.update_header();
                }
            }
            Event::Key { key, ctrl, shift } => {
                let (used, done) = self.cards.key(key, ctrl, shift);
                self.done(window, done);
                if !used && key == Key::Escape {
                    if self.scene.end_lesson() {
                    } else if self.is_middle_open() {
                        self.close_middle();
                        self.refresh();
                    } else {
                        self.select(None, None);
                    }
                }
            }
            Event::Typed(c) => self.cards.write(c.encode_utf8(&mut [0; 4])),
            Event::Activated => {
                self.aside = false;
                self.dirty = true;
                self.cards.activated();
            }
            Event::Deactivated => {
                self.aside = true;
                self.cards.deactivated();
            }
            Event::Woken => {}
            Event::Resumed => self.second_at = Instant::now(),
            Event::Closing => {
                self.save(true);
                self.notifier = None;
                self.hub = None;
                self.closed = true;
            }
        }
    }

    fn tick(&mut self, window: &mut Window) -> Option<Instant> {
        if self.closed {
            return None;
        }
        let start = Instant::now();
        // The first report is seen at once. More of them come in bursts on other threads, and are gathered.
        if self.news.changed.swap(false, Ordering::AcqRel) && self.refresh_at.is_none() {
            self.refresh_at = Some(self.refreshed + GATHER);
        }
        for change in std::mem::take(&mut *lock(&self.news.statuses)) {
            self.notify(&change);
        }
        let noticed = lock(&self.news.noticed).take();
        if let Some(key) = noticed {
            let session = key.and_then(|key| self.store.look().tables.into_iter().find(|s| s.key() == key));
            if session.is_none() || !self.note_clicked(session) {
                window.to_front();
            }
        }
        let refusal = lock(&self.news.refusal).take();
        if let Some(text) = refusal {
            self.show_refusal(text);
            self.update_header();
        }
        let connected = lock(&self.news.connected).take();
        if connected.is_some() {
            (self.connecting, self.connected) = (false, connected);
            self.show_connecting();
        }
        if self.hub_at.is_some_and(|at| at <= start) {
            self.start_hub();
        }
        if self.demo_at.is_some_and(|at| at <= start) {
            self.demo_step += 1;
            demo_data::step(&self.store, self.demo_step, self.busy);
            self.demo_at = Some(start + Duration::from_secs(3));
        }
        if self.refresh_at.is_some_and(|at| at <= start) || self.second_at <= start {
            self.refresh_at = None;
            self.refresh();
            // Durations and "no signal" change without any report arriving. Ghosts count down by the second.
            self.second_at = start + Duration::from_secs(if self.ghosts { 1 } else { 10 });
        }
        if self.save_at <= start {
            self.save(false);
            self.save_at = start + Duration::from_secs(3);
        }
        if self.wake_at <= start {
            self.wake_at = start + Duration::from_secs(60);
            if self.hub.is_some() && self.store.knows_t3() {
                connect::wake_reporter();
            }
        }

        let mut next = [self.refresh_at, self.hub_at, self.demo_at, self.hub.is_some().then_some(self.save_at), Some(self.second_at)].into_iter().flatten().min();
        if !self.minimized {
            let at = self.follow_steps(start);
            next = [next, at].into_iter().flatten().min();
            let at = self.draw_when_due(window);
            next = [next, at].into_iter().flatten().min();
        }
        next
    }
}

// Small building blocks

fn card(content: Node, width: f64) -> Node {
    let frame = Kind::Frame { child: Some(Box::new(content)), fill: Color::WHITE, border: None, radius: 18.0, padding: Edges::both(22.0, 22.0), shadow: true };
    Node::new(frame).with_width(width)
}

/// The content goes up to the edge of the card when it is scrolled, and the scroll bar stands beside it.
fn long_card(content: Node, width: f64) -> Node {
    let (child, padding) = (Some(Box::new(scroll(content.margin(Edges::new(0.0, 22.0, 16.0, 22.0))))), Edges::new(22.0, 0.0, 6.0, 0.0));
    Node::new(Kind::Frame { child, fill: Color::WHITE, border: None, radius: 18.0, padding, shadow: true }).with_width(width)
}

fn title_row(title: &str, close: Act) -> Node {
    dock(button("Close", close), text(title, 20.0, INK, Weight::Bold))
}
