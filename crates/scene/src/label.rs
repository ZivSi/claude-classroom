//! The pill next to a robot: project name and status, in words as well as colour.

use crate::bubble;
use crate::paint::{self, WHITE};
use classroom_core::{Mood, Session, SessionStatus, Time};
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, PathBuilder, Pen, Point, Rect, Size, Text, Weight};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// With three lines: a name of two and the status, or a longer name of whoever has finished. A shorter one is lower, in the middle of that.
pub const WIDTH: f64 = 140.0;
pub const HEIGHT: f64 = 66.0;
const LINE: f64 = 17.0;
const SIZE: f64 = 14.5;

type Lines = Rc<[String]>;

thread_local! {
    /// The lines of each name, because they are looked for in each picture. One for each of the ways to write it.
    static NAMES: RefCell<HashMap<String, [Option<Lines>; 8]>> = RefCell::default();
}

/// What stands beside the name.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// A line with the status is below it.
    Status,
    /// A green tick is before it.
    Done,
    /// It stands on the pill for a pull request.
    Pull,
    /// The same for whoever needs the person or has stopped.
    Alert,
}

/// It has finished, and something that the person asked for is missing. As long as fits beside the ×.
pub const NOT_DONE: &str = "Not done";

impl Way {
    fn of(session: &Session, status: SessionStatus, now: Time) -> Way {
        match status {
            SessionStatus::Finished if session.pull_for_you(now).is_some() => Way::Pull,
            SessionStatus::Finished if session.verdict().is_some_and(classroom_core::Verdict::is_missing) => Way::Alert,
            SessionStatus::Finished => Way::Done,
            SessionStatus::NeedsYou | SessionStatus::Failed => Way::Alert,
            _ if session.worry(now).is_some() => Way::Alert,
            _ => Way::Status,
        }
    }
}

/// Where a line of the name begins, and how wide it can be. Only the first one leaves room for the tick and the ×.
fn place(line: usize, way: Way, close: bool) -> (f64, f64) {
    if way == Way::Alert {
        return (53.0, 172.0);
    }
    let (tick, cross) = (if way == Way::Done && line == 0 { 17.0 } else { 0.0 }, if close && line == 0 { 18.0 } else { 0.0 });
    (11.0 + tick, WIDTH - 20.0 - tick - cross)
}

/// What is written. Whoever has finished has a green tick, and no word for it that takes room from the name.
fn lines(session: &Session, status: SessionStatus, way: Way) -> Lines {
    let close = has_close(session, status);
    let (name, slot) = (session.name(), way as usize * 2 + usize::from(close));
    NAMES.with_borrow_mut(|known| {
        if let Some(all) = known.get(name).and_then(|ways| ways[slot].clone()) {
            return all;
        }
        if known.len() > 300 {
            known.clear();
        }
        let all = split(name, way, close);
        known.entry(name.to_owned()).or_default()[slot] = Some(all.clone());
        all
    })
}

fn width(words: &str, way: Way) -> f64 {
    let (size, weight) = if way == Way::Alert { (ALERT_NAME, Weight::Bold) } else { (SIZE, Weight::SemiBold) };
    Text::new(words, size, WHITE, weight, f64::INFINITY).width()
}

fn split(name: &str, way: Way, close: bool) -> Lines {
    let most = if way == Way::Done { 3 } else { 2 };
    let (mut all, mut rest) = (Vec::new(), name.trim());
    while all.len() + 1 < most {
        let room = place(all.len(), way, close).1;
        let fits = |words: &str| width(words, way) <= room;
        if fits(rest) {
            break;
        }
        // Between two words, or in the middle of a very long one.
        let ends = rest.match_indices([' ', '-', '_', '/']).map(|(at, sign)| at + usize::from(sign != " "));
        let end = ends.take_while(|at| fits(rest.get(..*at).unwrap_or_default())).last().filter(|at| *at > 0);
        let end = end.or_else(|| rest.char_indices().map(|(at, _)| at).take_while(|at| fits(rest.get(..*at).unwrap_or_default())).last()).unwrap_or(0);
        let (first, more) = rest.split_at(end);
        all.push(first.to_owned());
        rest = more.trim_start();
    }
    all.push(rest.to_owned());
    all.into()
}

/// How much higher it is than with one line for its name, for whoever needs the person.
pub fn above_one_line(session: &Session, now: Time) -> f64 {
    let status = session.status_at(now);
    let way = Way::of(session, status, now);
    if way == Way::Alert { alert_size(&lines(session, status, way)).h - alert_size(&[String::new()]).h } else { 0.0 }
}

/// Where it is drawn.
pub fn shown(center: Point, session: &Session, status: SessionStatus, now: Time) -> Rect {
    let way = Way::of(session, status, now);
    if way == Way::Pull {
        // It is a little tilted.
        let Size { w, h } = pull_size(session.name());
        return Rect::new(center.x - w / 2.0, center.y - h / 2.0 - 4.0, w, h + 8.0);
    }
    if way == Way::Alert {
        let Size { w, h } = alert_size(&lines(session, status, way));
        let w = if session.waits_for_reply() { w.max(ASKS_WIDTH) } else { w };
        return Rect::new(center.x - w / 2.0, center.y - h / 2.0, w, h);
    }
    let count = lines(session, status, way).len() + usize::from(way != Way::Done);
    let high = 15.0 + LINE * count as f64;
    Rect::new(center.x - WIDTH / 2.0, center.y - high / 2.0, WIDTH, high)
}

/// Whoever rests on the sofa: its chat is settled.
pub const SETTLED: (&str, Color) = ("Settled", Color::hex("#15803D"));

/// Whoever has finished and opened a pull request.
pub const PULL: (&str, Color) = ("PR for you", Color::hex("#E8C21A"));

/// Whoever worked when the connection broke.
pub const OFFLINE: &str = "Offline";
/// Whoever has ended the turn with a question.
pub const ASKS: &str = "Needs acknowledgement";
/// Whoever waits for a command in the background.
pub const WAITING: (&str, Color) = (bubble::WAITING, Color::hex("#0F766E"));

pub fn describe(status: SessionStatus) -> (&'static str, Color) {
    match status {
        SessionStatus::Working => ("Working", Color::hex("#1F4CC0")),
        SessionStatus::NeedsYou => ("Needs you", Color::hex("#C2410C")),
        SessionStatus::Failed => ("Stopped", crate::failure::RED),
        SessionStatus::Finished => ("Finished", Color::hex("#15803D")),
        SessionStatus::Quiet => ("No signal", Color::hex("#4A5868")),
        SessionStatus::Gone => ("Gone", Color::hex("#4A5868")),
        _ => ("Idle", Color::hex("#4A5868")),
    }
}

/// The colours for how it goes: of the title, and behind it.
pub fn mood(mood: Mood) -> (Color, Color) {
    match mood {
        Mood::Good => (Color::hex("#15803D"), Color::hex("#E3F5E8")),
        Mood::Calm => (Color::hex("#2457D6"), Color::hex("#EBEFF3")),
        Mood::Stuck => (Color::hex("#B4400A"), Color::hex("#FFE6D6")),
    }
}

/// The sign of a mood, 20 wide: a tick, three dots or an exclamation mark, so that nobody has to know the colours apart.
pub fn draw_mood(c: &mut Canvas, at: Point, mood: Mood) {
    let status = match mood {
        Mood::Good => SessionStatus::Finished,
        Mood::Calm => SessionStatus::Working,
        Mood::Stuck => SessionStatus::NeedsYou,
    };
    c.ellipse(self::mood(mood).0, None, at, 10.0, 10.0);
    draw_icon(c, at, status, WHITE, 0.0);
}

/// The latest steps as a row of small marks: a dot, or a cross for one that failed. `at`: the middle of the first one.
pub fn draw_steps(c: &mut Canvas, at: Point, steps: &[bool]) {
    let pen = Pen::hex("#B4400A", 2.0).round();
    for (i, went_well) in steps.iter().enumerate() {
        let near = |x: f64, y: f64| at + Point::new(i as f64 * STEP + x, y);
        if *went_well {
            c.ellipse(Color::hex("#6F88A3"), None, near(0.0, 0.0), 3.0, 3.0);
        } else {
            c.line(pen, near(-3.0, -3.0), near(3.0, 3.0));
            c.line(pen, near(-3.0, 3.0), near(3.0, -3.0));
        }
    }
}

/// From one mark to the next.
pub const STEP: f64 = 13.0;

pub fn area(center: Point) -> Rect {
    Rect::new(center.x - WIDTH / 2.0, center.y - HEIGHT / 2.0, WIDTH, HEIGHT)
}

/// The × on a label. Whoever has left the computer can be sent away, and whoever has finished to the sofa. Not with a pull request: a click there leads to it.
pub fn has_close(session: &Session, status: SessionStatus) -> bool {
    let has_pull = status == SessionStatus::Finished && session.pull.as_ref().is_some_and(|pull| pull.waits);
    status == SessionStatus::Gone || (!has_pull && status != SessionStatus::Working && (session.waits_closed() || session.waits_to_be_seen()))
}

pub fn close_area(center: Point, session: &Session, status: SessionStatus, now: Time) -> Rect {
    let area = shown(center, session, status, now);
    if Way::of(session, status, now) == Way::Alert {
        return Rect::new(area.right() - 34.0, area.center().y - 15.0, 30.0, 30.0);
    }
    // In the middle of a label with one line
    Rect::new(area.right() - 26.0, area.y, 26.0, if area.h < 40.0 { area.h } else { 26.0 })
}

/// Shows which label is selected, or under the mouse.
pub(crate) fn edge(selected: bool, hovered: bool) -> Option<Pen> {
    if selected {
        Some(paint::pen(Color::hex("#123A66"), 2.5))
    } else if hovered {
        Some(paint::pen(Color::hex("#4E9BDD"), 2.0))
    } else {
        None
    }
}

/// The words below the name. Whoever has finished shows only a sign for them.
pub fn says(session: &Session, now: Time) -> String {
    let status = session.status_at(now);
    if let Some(worry) = session.worry(now) {
        return worry.head.clone();
    }
    match status {
        SessionStatus::Finished if Way::of(session, status, now) == Way::Alert => NOT_DONE.into(),
        SessionStatus::NeedsYou if session.waits_for_reply() => ASKS.into(),
        SessionStatus::Quiet if session.is_offline(now) => OFFLINE.into(),
        // Only so many fit at the computer.
        SessionStatus::Working => match session.crew(now).count() {
            crew if crew > crate::crew::MAX_SHOWN => format!("{crew} agents"),
            _ => Some(bubble::words(session, now)).filter(|words| !words.is_empty()).unwrap_or(describe(status).0).to_owned(),
        },
        _ => describe(status).0.into(),
    }
}

/// `head`: whom it points at. `ghosts_stay_for` is in milliseconds.
pub fn draw(c: &mut Canvas, center: Point, head: Point, session: &Session, now: Time, time: f64, selected: bool, hovered: bool, ghosts_stay_for: Option<i64>) {
    let status = session.status_at(now);
    let way = Way::of(session, status, now);
    if way == Way::Pull {
        return draw_pull(c, center, session.name(), time, selected, hovered);
    }
    let color = describe(status).1;
    let color = if session.is_waiting(now) { WAITING.1 } else { color };
    if way == Way::Alert {
        let close = has_close(session, status).then(|| close_area(center, session, status, now).center());
        return draw_alert(c, shown(center, session, status, now), &lines(session, status, way), &says(session, now), close, time, selected, hovered);
    }
    let mut text = says(session, now);
    let since = session.gone_since(now).filter(|_| status == SessionStatus::Gone);
    if let (Some(since), Some(stay)) = (since, ghosts_stay_for) {
        let seconds = since.saturating_add(stay).saturating_sub(now) as f64 / 1000.0;
        let left = if seconds > 60.0 { format!(" · {} min", (seconds / 60.0).ceil()) } else { format!(" · {} s", seconds.ceil().max(0.0) as i64) };
        text += &left;
    }
    let gone = has_close(session, status);
    let area = shown(center, session, status, now);

    draw_glass(c, area, head, selected, hovered);

    for (i, line) in lines(session, status, way).iter().enumerate() {
        let (x, room) = place(i, way, gone);
        let name = Text::new(line, SIZE, Color::hex("#10243F"), Weight::SemiBold, room);
        c.text(&name, area.top_left() + Point::new(x, 6.5 + LINE * i as f64));
    }
    if gone {
        draw_cross(c, close_area(center, session, status, now).center());
    }
    if way == Way::Done {
        return draw_icon(c, Point::new(area.x + 17.0, area.y + 16.0), status, color, time);
    }
    let text = Text::new(&text, 13.5, color, Weight::SemiBold, WIDTH - 41.0);
    // The dots go on after the words. All other signs are before them.
    let works = status == SessionStatus::Working;
    let (sign, left) = if works { (text.width() + 24.5, 11.0) } else { (18.0, 30.0) };
    draw_icon(c, Point::new(area.x + sign, area.bottom() - if works { 13.0 } else { 14.5 }), status, color, time);
    c.text(&text, Point::new(area.x + left, area.bottom() - 23.5));
}

fn draw_cross(c: &mut Canvas, at: Point) {
    let pen = paint::round_pen(Color::hex("#123A66"), 2.2);
    c.line(pen, at + Point::new(-4.0, -4.0), at + Point::new(4.0, 4.0));
    c.line(pen, at + Point::new(-4.0, 4.0), at + Point::new(4.0, -4.0));
}

const ALERT_NAME: f64 = 15.5;

/// So wide is a label with all of `ASKS`.
const ASKS_WIDTH: f64 = 264.0;

/// As wide and high as its name needs, up to a point.
fn alert_size(name: &[String]) -> Size {
    let widest = name.iter().map(|line| width(line, Way::Alert)).fold(0.0, f64::max);
    Size { w: (widest + 92.0).clamp(160.0, 264.0), h: 36.0 + 18.0 * name.len() as f64 }
}

/// Whoever needs the person: a pill of rosy glass that glows, with a red sign. `close`: where its × is, in place of the arrow.
fn draw_alert(c: &mut Canvas, pill: Rect, name: &[String], words: &str, close: Option<Point>, time: f64, selected: bool, hovered: bool) {
    thread_local! {
        static GLASS: Brush = Brush::linear(
            &[(0.0, Color::hex("#FAFFEDF0")), (0.45, Color::hex("#FAFBCCD8")), (0.7, Color::hex("#FAFBD0DA")), (1.0, Color::hex("#FAFFE9EC"))],
            Point::new(0.0, 0.0),
            Point::new(1.0, 1.0),
        );
    }
    let (breath, round, red) = (0.5 + 0.5 * (time * 2.4).sin(), 27.0, Color::hex("#FF4B4B"));
    let strong = if selected || hovered { 0.95 } else { 0.55 + 0.3 * breath };
    glow(c, pill, round, 10.0, Color::hex("#FF5464"), strong);
    c.rect(GLASS.with(Brush::clone), Some(paint::pen(Color::hex("#FFF6F7"), rim(selected, hovered))), pill, round, round);

    // The corners are round because the pen is.
    let sign = Point::new(pill.x + 29.0, pill.center().y);
    let corners = [(0.0, -9.0), (10.0, 7.5), (-10.0, 7.5)].map(|(x, y)| sign + Point::new(x, y));
    c.polygon(red, Some(Pen::new(red, 6.0).round_join()), &corners);
    c.line(paint::round_pen(WHITE, 2.8), sign + Point::new(0.0, -4.5), sign + Point::new(0.0, 1.5));
    c.ellipse(WHITE, None, sign + Point::new(0.0, 6.6), 1.7, 1.7);

    let left = pill.x + 53.0;
    let room = pill.right() - 37.0 - left;
    for (i, line) in name.iter().enumerate() {
        c.text(&Text::new(line, ALERT_NAME, Color::hex("#1B2140"), Weight::Bold, room), Point::new(left, pill.y + 7.0 + 18.0 * i as f64));
    }
    c.text(&Text::new(words, 13.0, Color::hex("#5B5876"), Weight::SemiBold, room), Point::new(left, pill.bottom() - 26.5));
    if let Some(at) = close {
        draw_cross(c, at);
    } else {
        let (at, pen) = (Point::new(pill.right() - 21.0, pill.center().y), paint::round_pen(Color::hex("#2B2530"), 2.8));
        c.line(pen, at + Point::new(-2.5, -5.0), at + Point::new(2.5, 0.0));
        c.line(pen, at + Point::new(2.5, 0.0), at + Point::new(-2.5, 5.0));
    }
    draw_rays(c, pill, Color::hex("#FF6B66"), 1.5 * breath);
}

/// Two of them, at the corner of a pill.
fn draw_rays(c: &mut Canvas, pill: Rect, color: Color, far: f64) {
    for (a, b) in [((-3.0, -8.0), (-10.0, -19.0)), ((-10.0, 0.0), (-22.0, -6.0))] {
        let end = |p: (f64, f64)| Point::new(pill.x + 14.0 + p.0 - far, pill.y + 4.0 + p.1 - far);
        c.line(paint::round_pen(color, 4.0), end(a), end(b));
    }
}

/// A speech bubble of light glass, whose rim shines.
fn draw_glass(c: &mut Canvas, area: Rect, head: Point, selected: bool, hovered: bool) {
    thread_local! {
        static GLASS: Brush = Brush::linear(
            &[(0.0, Color::hex("#F8FBEBE2")), (0.3, Color::hex("#F8E9E6F4")), (0.65, Color::hex("#F8D3DBF8")), (1.0, Color::hex("#F8C6D3FA"))],
            Point::new(0.0, 0.1),
            Point::new(1.0, 0.9),
        );
    }
    let strength = if selected || hovered { 0.75 } else { 0.45 };
    glow(c, area, ROUND.min(area.h / 2.0), if selected { 6.0 } else { 4.0 }, WHITE, strength);
    let pen = Pen::new(WHITE, rim(selected, hovered)).round_join();
    c.geometry(GLASS.with(Brush::clone), Some(pen), &speech(area, head));
}

/// A light around a label that gets weaker outwards, up to `reach`. Real blur took four times as long as all the rest of the room. This is a few plain
/// shapes, and more of them only where one is so near that they could be seen.
fn glow(c: &mut Canvas, area: Rect, round: f64, reach: f64, color: Color, strength: f64) {
    let steps = (reach * c.transform().mean_scale() / 1.6).round().clamp(2.0, 14.0);
    let each = 1.0 - (1.0 - strength).powf(1.0 / steps);
    for step in 1..=steps as i32 {
        let far = reach * f64::from(step) / steps;
        c.rect(color.with_alpha((255.0 * each) as u8), None, area.inflate(far), round + far, round + far);
    }
}

/// How wide the edge of a label is.
fn rim(selected: bool, hovered: bool) -> f64 {
    if selected || hovered { 2.6 } else { 1.6 }
}

const ROUND: f64 = 17.0;

/// A box with a tail towards the head, if that is above or below it. One that is far aside has none: it would point at somebody else.
fn speech(area: Rect, head: Point) -> Geometry {
    let (l, t, r, b) = (area.x, area.y, area.right(), area.bottom());
    let x = head.x.max(l + ROUND + 9.0).min(r - ROUND - 9.0);
    let round = ROUND.min(area.h / 2.0);
    let is_near = (l - 20.0..=r + 20.0).contains(&head.x);
    let at = Point::new;
    let mut path = PathBuilder::new();
    path.begin(at(l + round, t), true);
    if is_near && head.y < t {
        path.line_to(at(x - 9.0, t)).quad_to(at(x - 6.5, t), at(x - 5.0, t - 2.5)).line_to(at(x - 1.3, t - 8.5));
        path.quad_to(at(x, t - 10.5), at(x + 1.3, t - 8.5)).line_to(at(x + 5.0, t - 2.5)).quad_to(at(x + 6.5, t), at(x + 9.0, t));
    }
    path.line_to(at(r - round, t)).arc_to(at(r, t + round), round, round, 0.0, false, true);
    path.line_to(at(r, b - round)).arc_to(at(r - round, b), round, round, 0.0, false, true);
    if is_near && head.y > b {
        path.line_to(at(x + 9.0, b)).quad_to(at(x + 6.5, b), at(x + 5.0, b + 2.5)).line_to(at(x + 1.3, b + 8.5));
        path.quad_to(at(x, b + 10.5), at(x - 1.3, b + 8.5)).line_to(at(x - 5.0, b + 2.5)).quad_to(at(x - 6.5, b), at(x - 9.0, b));
    }
    path.line_to(at(l + round, b)).arc_to(at(l, b - round), round, round, 0.0, false, true);
    path.line_to(at(l, t + round)).arc_to(at(l + round, t), round, round, 0.0, false, true);
    path.end(true).build()
}

const PULL_NAME: f64 = 12.0;

/// As wide as its name needs, up to a point.
fn pull_size(name: &str) -> Size {
    let name = Text::new(name, PULL_NAME, WHITE, Weight::SemiBold, f64::INFINITY).width();
    Size { w: (name + 75.0).clamp(150.0, 252.0), h: 41.0 }
}

/// The person has a pull request to review: a pill of warm glass with a golden rim that breathes, a little tilted.
fn draw_pull(c: &mut Canvas, center: Point, name: &str, time: f64, selected: bool, hovered: bool) {
    let rgb = Color::hex;
    let across = |stops: &[(f64, Color)]| Brush::linear(stops, Point::new(0.0, 0.0), Point::new(1.0, 0.0));
    thread_local! {
        static LOOK: std::cell::OnceCell<[Brush; 3]> = const { std::cell::OnceCell::new() };
    }
    let [glass, ember, light] = LOOK.with(|look| {
        look.get_or_init(|| {
            [
                across(&[(0.0, rgb("#F2E3B565")), (0.2, rgb("#F2D2AC76")), (0.42, rgb("#F2D3BCA6")), (0.8, rgb("#F2CDBDBE")), (1.0, rgb("#F2EBD5BF"))]),
                Brush::radial(&[(0.0, rgb("#FFA8701F")), (0.55, rgb("#A0B37D30")), (1.0, rgb("#00C08A3C"))]),
                Brush::radial(&[(0.0, rgb("#FFFFF3CF")), (0.35, rgb("#90FFD98A")), (1.0, rgb("#00FFC860"))]),
            ]
        })
        .clone()
    });
    let (breath, at) = (0.5 + 0.5 * (time * 2.4).sin(), |x: f64, y: f64| Point::new(x, y));
    let Size { w, h } = pull_size(name);
    let pill = Rect::new(-w / 2.0, -h / 2.0, w, h);
    let round = pill.h / 2.0;
    c.with_transform(Matrix::rotate(-0.045) * Matrix::translate(center.x, center.y), |c| {
        // Its light on the floor
        c.with_opacity(0.45 + 0.25 * breath, |c| {
            c.ellipse(light.clone(), None, at(-w * 0.23, round + 10.0), w * 0.21, 4.5);
            c.ellipse(light.clone(), None, at(w * 0.27, round + 7.0), w * 0.17, 4.0);
        });
        let strong = if selected || hovered { 0.8 } else { 0.4 + 0.25 * breath };
        glow(c, pill, round, 9.0, rgb("#FFCE6E"), strong);
        c.rect(glass, None, pill, round, round);
        c.ellipse(ember, None, at(pill.x + 22.0, 0.0), 20.0, 19.0);
        c.rect(Brush::None, Some(paint::pen(rgb("#FFE9A8"), rim(selected, hovered))), pill, round, round);
        c.ellipse(light, None, at(w * (0.08 + 0.18 * (time * 0.7).sin()), pill.y), 24.0, 3.8);

        // A branch that comes back
        let (gold, x) = (rgb("#FFEB9C"), pill.x + 22.0);
        let pen = paint::round_pen(gold, 2.0);
        for (from, to) in [((-3.4, -6.8), (-5.2, 6.8)), ((-3.8, -0.8), (4.9, -2.6)), ((4.9, -2.6), (6.0, 5.6))] {
            c.line(pen, at(x + from.0, from.1), at(x + to.0, to.1));
        }
        for (dx, y, size) in [(-3.4, -7.1, 3.1), (-5.2, 6.8, 3.1), (6.0, 5.6, 3.1), (4.5, -2.6, 2.1)] {
            c.ellipse(gold, None, at(x + dx, y), size, size);
        }

        let left = pill.x + 43.0;
        c.text(&Text::new("PR for you", 14.5, rgb("#241A17"), Weight::Bold, f64::INFINITY), at(left, -17.5));
        c.text(&Text::new(name, PULL_NAME, rgb("#3F302C"), Weight::SemiBold, pill.right() - 30.0 - left), at(left, 1.0));

        let x = pill.right() - 17.0;
        c.ellipse(rgb(if hovered { "#FFF6DF" } else { "#FFE3BA" }), None, at(x, 0.0), 10.0, 10.0);
        let pen = paint::round_pen(rgb("#33261F"), 2.2);
        c.line(pen, at(x - 1.6, -3.7), at(x + 2.1, 0.0));
        c.line(pen, at(x + 2.1, 0.0), at(x - 1.6, 3.7));

        draw_rays(c, pill, rgb("#FFD873"), 1.5 * breath);
    });
}

fn draw_icon(c: &mut Canvas, at: Point, status: SessionStatus, color: Color, time: f64) {
    let pen = Pen::new(color, 2.0).round();
    let near = |x: f64, y: f64| at + Point::new(x, y);
    match status {
        SessionStatus::Working => {
            for i in 0..3 {
                let n = i as f64;
                let color = if color == WHITE || color == WAITING.1 { color } else { [Color::hex("#5AA2FF"), Color::hex("#3B7DF5"), color][i] };
                c.ellipse(color, None, near((n - 1.0) * 6.0, (time * 7.0 - n).sin() * 1.6), 2.2, 2.2);
            }
        }
        SessionStatus::NeedsYou | SessionStatus::Failed => {
            c.line(pen, near(0.0, -5.0), near(0.0, 1.0));
            c.ellipse(color, None, near(0.0, 4.6), 1.3, 1.3);
        }
        SessionStatus::Finished => {
            c.line(pen, near(-4.5, 0.0), near(-1.5, 3.5));
            c.line(pen, near(-1.5, 3.5), near(4.5, -3.5));
        }
        _ => c.line(pen, near(-3.0, 0.0), near(3.0, 0.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_use_all_the_room_they_have() {
        let of = |name: &str, status| {
            let session = Session { nickname: name.into(), status, completed_at: (status == SessionStatus::Finished).then_some(1), ..Session::default() };
            lines(&session, status, Way::of(&session, status, 2)).to_vec()
        };
        use SessionStatus::{Finished, Working};
        assert_eq!(vec!["Docs"], of(" Docs ", Finished));
        assert_eq!(vec!["Make the", "parser accept", "empty lines"], of("Make the parser accept empty lines", Finished));
        assert_eq!(vec!["Fix the login", "page on mobile"], of("Fix the login page on mobile", Working));
        assert_eq!(vec!["update-", "dependencies-", "and-lockfiles"], of("update-dependencies-and-lockfiles", Finished));
        // Nothing of it gets lost, whatever it is. What does not fit is cut off when it is drawn.
        let family = "👩‍👩‍👧‍👦".repeat(7);
        for name in ["Internationalizationconfigurationmanager", "תקן את דף הכניסה לנייד", &family, "   a   b   ", "--------------------------", ""] {
            for status in [Finished, Working] {
                let (all, bare) = (of(name, status), |text: &str| text.replace(' ', ""));
                assert!(all.len() <= if status == Finished { 3 } else { 2 });
                assert_eq!(bare(if name.is_empty() { &all[0] } else { name }), bare(&all.concat()));
            }
        }
    }

    #[test]
    fn a_name_is_measured_once() {
        let session = Session { nickname: "Fix the login page on mobile".into(), ..Session::default() };
        let one = lines(&session, SessionStatus::Working, Way::Status);
        assert!(Rc::ptr_eq(&one, &lines(&session, SessionStatus::Working, Way::Status)));
        assert!(!Rc::ptr_eq(&one, &lines(&session, SessionStatus::Finished, Way::Done)));
        assert!(Rc::ptr_eq(&one, &lines(&session, SessionStatus::Working, Way::Status)), "each way to write it is kept");
    }
}
