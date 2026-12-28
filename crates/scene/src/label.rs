//! The pill next to a robot: project name and status, in words as well as colour.

use crate::paint::{self, WHITE};
use classroom_core::{Mood, Session, SessionStatus, Time};
use classroom_gfx::{Canvas, Color, Pen, Point, Rect, Text, Weight};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// With three lines: a name of two and the status, or a longer name of whoever has finished. A shorter one is lower, in the middle of that.
pub const WIDTH: f64 = 140.0;
pub const HEIGHT: f64 = 66.0;
const LINE: f64 = 17.0;
const SIZE: f64 = 14.5;

thread_local! {
    /// The lines of each name, because they are looked for in each picture.
    static NAMES: RefCell<HashMap<(String, u8, bool), Rc<[String]>>> = RefCell::default();
}

/// What is written, and how wide that can be. Whoever has finished has a green tick, and no word for it that takes room from the name.
fn lines(session: &Session, status: SessionStatus) -> (Rc<[String]>, f64) {
    let (most, close) = (if status == SessionStatus::Finished { 3 } else { 2 }, has_close(session, status));
    let room = WIDTH - if close { 38.0 } else { 20.0 } - if most == 3 { 17.0 } else { 0.0 };
    let fits = |words: &str| Text::new(words, SIZE, WHITE, Weight::SemiBold, f64::INFINITY).width() <= room;
    let split = |name: &str| {
        let (mut all, mut rest) = (Vec::new(), name.trim());
        while all.len() + 1 < most as usize && !fits(rest) {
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
    };
    let all = NAMES.with_borrow_mut(|known| {
        if known.len() > 300 {
            known.clear();
        }
        known.entry((session.name().to_owned(), most, close)).or_insert_with(|| split(session.name())).clone()
    });
    (all, room)
}

/// Where it is drawn.
fn shown(center: Point, session: &Session, status: SessionStatus) -> Rect {
    let count = lines(session, status).0.len() + usize::from(status != SessionStatus::Finished);
    let high = 15.0 + LINE * count as f64;
    Rect::new(center.x - WIDTH / 2.0, center.y - high / 2.0, WIDTH, high)
}

/// Whoever rests on the sofa: its chat is settled.
pub const SETTLED: (&str, Color) = ("Settled", Color::hex("#15803D"));

pub fn describe(status: SessionStatus) -> (&'static str, Color) {
    match status {
        SessionStatus::Working => ("Working", Color::hex("#2457D6")),
        SessionStatus::NeedsYou => ("Needs you", Color::hex("#C2410C")),
        SessionStatus::Failed => ("Stopped", crate::failure::RED),
        SessionStatus::Finished => ("Finished", Color::hex("#15803D")),
        SessionStatus::Quiet => ("No signal", Color::hex("#6B5B68")),
        SessionStatus::Gone => ("Gone", Color::hex("#6B5B68")),
        _ => ("Idle", Color::hex("#6B5B68")),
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
            c.ellipse(Color::hex("#9A7088"), None, near(0.0, 0.0), 3.0, 3.0);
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

pub fn close_area(center: Point, session: &Session, status: SessionStatus) -> Rect {
    let area = shown(center, session, status);
    Rect::new(area.right() - 26.0, area.y, 26.0, 26.0)
}

/// Shows which label is selected, or under the mouse.
pub(crate) fn edge(selected: bool, hovered: bool) -> Option<Pen> {
    if selected {
        Some(paint::pen(Color::hex("#5A1440"), 2.5))
    } else if hovered {
        Some(paint::pen(Color::hex("#D9709F"), 2.0))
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
    let area = shown(center, session, status);
    let ink = |normal: Color| if attention { WHITE } else { normal };

    c.rect(Color::hex("#22A0205F"), None, area.translate(Point::new(0.0, 3.0)), 14.0, 14.0);
    c.rect(if attention { color } else { WHITE }, edge(selected, hovered), area, 14.0, 14.0);

    let is_done = status == SessionStatus::Finished;
    let (all, room) = lines(session, status);
    for (i, line) in all.iter().enumerate() {
        let name = Text::new(line, SIZE, ink(Color::hex("#3A0F2B")), Weight::SemiBold, room);
        c.text(&name, area.top_left() + Point::new(if is_done { 28.0 } else { 11.0 }, 6.5 + LINE * i as f64));
    }
    if gone {
        let x = close_area(center, session, status).center();
        let pen = paint::round_pen(ink(Color::hex("#5A1440")), 2.2);
        c.line(pen, x + Point::new(-4.0, -4.0), x + Point::new(4.0, 4.0));
        c.line(pen, x + Point::new(-4.0, 4.0), x + Point::new(4.0, -4.0));
    }
    if is_done {
        return draw_icon(c, Point::new(area.x + 17.0, area.center().y), status, color, time);
    }
    draw_icon(c, Point::new(area.x + 18.0, area.bottom() - 14.5), status, ink(color), time);
    c.text(&Text::new(&text, 13.5, ink(color), Weight::SemiBold, WIDTH - 40.0), Point::new(area.x + 30.0, area.bottom() - 23.5));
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
