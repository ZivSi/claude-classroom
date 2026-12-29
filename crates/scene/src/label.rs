//! The pill next to a robot: project name and status, in words as well as colour.

use crate::paint::{self, WHITE};
use classroom_core::{Mood, Session, SessionStatus, Time};
use classroom_gfx::{Brush, Canvas, Color, Pen, Point, Rect, Text, Weight};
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
    static NAMES: RefCell<HashMap<String, [Option<Lines>; 6]>> = RefCell::default();
}

/// What stands beside the name.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// A line with the status is below it.
    Status,
    /// A green tick is before it.
    Done,
    /// "PR for you" is above it.
    Pull,
}

impl Way {
    fn of(session: &Session, status: SessionStatus, now: Time) -> Way {
        match status {
            SessionStatus::Finished if session.pull_for_you(now).is_some() => Way::Pull,
            SessionStatus::Finished => Way::Done,
            _ => Way::Status,
        }
    }
}

/// Where a line of the name begins, and how wide it can be. Only the first one leaves room for the tick and the ×.
fn place(line: usize, way: Way, close: bool) -> (f64, f64) {
    let (tick, cross) = (if way == Way::Done && line == 0 { 17.0 } else { 0.0 }, if close && line == 0 && way != Way::Pull { 18.0 } else { 0.0 });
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

fn split(name: &str, way: Way, close: bool) -> Lines {
    let most = if way == Way::Done { 3 } else { 2 };
    let (mut all, mut rest) = (Vec::new(), name.trim());
    while all.len() + 1 < most {
        let room = place(all.len(), way, close).1;
        let fits = |words: &str| Text::new(words, SIZE, WHITE, Weight::SemiBold, f64::INFINITY).width() <= room;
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

/// Where it is drawn.
pub fn shown(center: Point, session: &Session, status: SessionStatus, now: Time) -> Rect {
    let way = Way::of(session, status, now);
    let count = lines(session, status, way).len() + usize::from(way != Way::Done);
    let high = 15.0 + LINE * count as f64;
    Rect::new(center.x - WIDTH / 2.0, center.y - high / 2.0, WIDTH, high)
}

/// Whoever rests on the sofa: its chat is settled.
pub const SETTLED: (&str, Color) = ("Settled", Color::hex("#15803D"));

/// Whoever has finished and opened a pull request.
pub const PULL: (&str, Color) = ("PR for you", Color::hex("#9A6200"));

pub fn describe(status: SessionStatus) -> (&'static str, Color) {
    match status {
        SessionStatus::Working => ("Working", Color::hex("#2457D6")),
        SessionStatus::NeedsYou => ("Needs you", Color::hex("#C2410C")),
        SessionStatus::Failed => ("Stopped", crate::failure::RED),
        SessionStatus::Finished => ("Finished", Color::hex("#15803D")),
        SessionStatus::Quiet => ("No signal", Color::hex("#566577")),
        SessionStatus::Gone => ("Gone", Color::hex("#566577")),
        _ => ("Idle", Color::hex("#566577")),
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

/// The × on a label. Whoever has left the computer can be sent away, and whoever has finished to the sofa.
pub fn has_close(session: &Session, status: SessionStatus) -> bool {
    status == SessionStatus::Gone || (status != SessionStatus::Working && (session.waits_closed() || session.waits_to_be_seen()))
}

pub fn close_area(center: Point, session: &Session, status: SessionStatus, now: Time) -> Rect {
    let area = shown(center, session, status, now);
    Rect::new(area.right() - 26.0, area.y, 26.0, 26.0)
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

/// `ghosts_stay_for` is in milliseconds.
pub fn draw(c: &mut Canvas, center: Point, session: &Session, now: Time, time: f64, selected: bool, hovered: bool, ghosts_stay_for: Option<i64>) {
    let status = session.status_at(now);
    let (text, color) = describe(status);
    let mut text = text.to_string();
    let since = session.gone_since(now).filter(|_| status == SessionStatus::Gone);
    if let (Some(since), Some(stay)) = (since, ghosts_stay_for) {
        let seconds = since.saturating_add(stay).saturating_sub(now) as f64 / 1000.0;
        let left = if seconds > 60.0 { format!(" · {} min", (seconds / 60.0).ceil()) } else { format!(" · {} s", seconds.ceil().max(0.0) as i64) };
        text += &left;
    }
    // Only so many fit at the computer.
    if status == SessionStatus::Working {
        let crew = session.crew(now).count();
        if crew > crate::crew::MAX_SHOWN {
            text = format!("{crew} agents");
        }
    }
    let attention = matches!(status, SessionStatus::NeedsYou | SessionStatus::Failed);
    let gone = has_close(session, status);
    let way = Way::of(session, status, now);
    let area = shown(center, session, status, now);
    let ink = |normal: Color| if attention { WHITE } else { normal };

    c.rect(Color::hex("#221F4F8F"), None, area.translate(Point::new(0.0, 3.0)), 14.0, 14.0);
    let edge = edge(selected, hovered);
    if way == Way::Pull {
        draw_gold(c, area, edge, time);
    } else {
        c.rect(if attention { color } else { WHITE }, edge, area, 14.0, 14.0);
    }

    let above = f64::from(u8::from(way == Way::Pull)) * LINE;
    for (i, line) in lines(session, status, way).iter().enumerate() {
        let (x, room) = place(i, way, gone);
        let name = Text::new(line, SIZE, ink(Color::hex("#10243F")), Weight::SemiBold, room);
        c.text(&name, area.top_left() + Point::new(x, 6.5 + above + LINE * i as f64));
    }
    if gone {
        let x = close_area(center, session, status, now).center();
        let pen = paint::round_pen(ink(Color::hex("#123A66")), 2.2);
        c.line(pen, x + Point::new(-4.0, -4.0), x + Point::new(4.0, 4.0));
        c.line(pen, x + Point::new(-4.0, 4.0), x + Point::new(4.0, -4.0));
    }
    if way == Way::Pull {
        return;
    }
    if way == Way::Done {
        return draw_icon(c, Point::new(area.x + 17.0, area.y + 16.0), status, color, time);
    }
    draw_icon(c, Point::new(area.x + 18.0, area.bottom() - 14.5), status, ink(color), time);
    c.text(&Text::new(&text, 13.5, ink(color), Weight::SemiBold, WIDTH - 40.0), Point::new(area.x + 30.0, area.bottom() - 23.5));
}

/// The person has a pull request to review: gold, with a glow that breathes and a shine that passes now and then.
fn draw_gold(c: &mut Canvas, area: Rect, edge: Option<Pen>, time: f64) {
    thread_local! {
        static GOLD: Brush = Brush::linear(&[(0.0, Color::hex("#FFF0A8")), (0.45, Color::hex("#FFCF33")), (1.0, Color::hex("#F0A800"))], Point::new(0.0, 0.0), Point::new(0.0, 1.0));
    }
    let breath = 0.5 + 0.5 * (time * 2.4).sin();
    for (far, strength) in [(8.0, 0.16), (4.0, 0.34)] {
        c.rect(Color::argb((255.0 * strength * (0.45 + 0.55 * breath)) as u8, 255, 190, 0), None, area.inflate(far), 14.0 + far, 14.0 + far);
    }
    let edge = edge.unwrap_or_else(|| paint::pen(Color::hex("#B97700"), 1.6));
    c.rect(GOLD.with(Brush::clone), Some(edge), area, 14.0, 14.0);
    let passed = time.rem_euclid(3.2) / 0.9;
    if passed < 1.0 {
        // It never reaches the round corners.
        let x = area.x + 20.0 + (area.w - 40.0) * passed;
        let shape = |wide: f64| [(5.0 - wide, 1.5), (5.0 + wide, 1.5), (wide - 5.0, area.h - 1.5), (-5.0 - wide, area.h - 1.5)].map(|(dx, y)| Point::new(x + dx, area.y + y));
        c.with_opacity((passed * std::f64::consts::PI).sin(), |c| {
            c.polygon(Color::hex("#70FFFFFF"), None, &shape(9.0));
            c.polygon(Color::hex("#B0FFFFFF"), None, &shape(4.0));
        });
    }
    let dark = Color::hex("#5A3400");
    let star = |at: Point, size: f64| {
        let corner = |i: usize| {
            let (sin, cos) = (i as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
            at + Point::new(sin, -cos) * (if i.is_multiple_of(2) { size } else { size * 0.36 })
        };
        std::array::from_fn::<Point, 8, _>(corner)
    };
    c.polygon(dark, None, &star(Point::new(area.x + 18.0, area.y + 15.5), 7.0));
    c.text(&Text::new("PR for you", 16.5, dark, Weight::Bold, WIDTH - 48.0), Point::new(area.x + 29.0, area.y + 4.5));
    c.polygon(WHITE, None, &star(Point::new(area.right() - 3.0, area.y + 2.0), 5.0 + 2.5 * breath));
}

fn draw_icon(c: &mut Canvas, at: Point, status: SessionStatus, color: Color, time: f64) {
    let pen = Pen::new(color, 2.0).round();
    let near = |x: f64, y: f64| at + Point::new(x, y);
    match status {
        SessionStatus::Working => {
            for i in 0..3 {
                let n = i as f64;
                c.ellipse(color, None, near((n - 1.0) * 5.0, (time * 7.0 - n).sin() * 1.8), 1.8, 1.8);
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
