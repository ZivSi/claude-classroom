//! The pill next to a robot: project name and status, in words as well as colour.

use crate::paint::{self, WHITE};
use classroom_core::{Mood, Session, SessionStatus, Time};
use classroom_gfx::{Canvas, Color, Pen, Point, Rect, Text, Weight};

const WIDTH: f64 = 128.0;
const HEIGHT: f64 = 50.0;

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
        Mood::Good => (Color::hex("#15803D"), Color::hex("#EDF8F0")),
        Mood::Calm => (Color::hex("#2457D6"), Color::hex("#EEF3FE")),
        Mood::Stuck => (Color::hex("#B4400A"), Color::hex("#FFF3E2")),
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

pub fn close_area(center: Point) -> Rect {
    Rect::new(center.x + WIDTH / 2.0 - 26.0, center.y - HEIGHT / 2.0, 26.0, 26.0)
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
    let area = area(center);
    let ink = |normal: Color| if attention { WHITE } else { normal };

    c.rect(Color::hex("#22A0205F"), None, area.translate(Point::new(0.0, 3.0)), 14.0, 14.0);
    c.rect(if attention { color } else { WHITE }, edge(selected, hovered), area, 14.0, 14.0);

    let gone = has_close(session, status);
    let name = Text::new(session.name(), 15.5, ink(Color::hex("#3A0F2B")), Weight::SemiBold, WIDTH - if gone { 38.0 } else { 20.0 });
    c.text(&name, area.top_left() + Point::new(11.0, 5.0));
    if gone {
        let x = close_area(center).center();
        let pen = paint::round_pen(ink(Color::hex("#5A1440")), 2.2);
        c.line(pen, x + Point::new(-4.0, -4.0), x + Point::new(4.0, 4.0));
        c.line(pen, x + Point::new(-4.0, 4.0), x + Point::new(4.0, -4.0));
    }
    draw_icon(c, area.top_left() + Point::new(18.0, 35.5), status, ink(color), time);
    c.text(&Text::new(&text, 13.5, ink(color), Weight::SemiBold, WIDTH - 40.0), area.top_left() + Point::new(30.0, 26.5));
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
