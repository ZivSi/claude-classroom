//! The speech bubble over a robot's head: its current action, or moving dots while it thinks.

use crate::paint;
use classroom_core::{Session, Time};
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Text, Weight};

/// How far the bubble pushes the label up.
pub const SPACE: f64 = 50.0;
/// Instead of an action, for whoever runs tests. Its dots move like those of somebody who thinks.
pub const TESTING: &str = "testing...";
/// The same for whoever makes a plan and does nothing else right now.
pub const PLANNING: &str = "planning...";

/// What the bubble of somebody at work says.
pub(crate) fn words(session: &Session, now: Time) -> &str {
    match session.action_at(now) {
        _ if session.is_testing(now) => TESTING,
        "" if session.is_planning(now) => PLANNING,
        action => action,
    }
}
const HEIGHT: f64 = 32.0;
const MAX_TEXT: f64 = 142.0;
const INK: Color = Color::hex("#10243F");

/// What a session was started for, shown while the mouse is on it. `matrix`: from where `tip` is to the window.
/// It stays inside `room`, and away from the `taken` parts of the window.
pub fn draw_mission(c: &mut Canvas, matrix: Matrix, tip: Point, mission: &str, room: Rect, taken: &[Rect]) {
    let text = Text::new(mission, 17.0, Color::WHITE, Weight::Bold, 300.0);
    let area = Rect::new(tip.x - text.width() / 2.0 - 14.0, tip.y - 43.0, text.width() + 28.0, 34.0);
    let shown = area.transform(matrix);
    let way = into(shown, room, taken) - shown.top_left();
    c.with_transform(matrix * Matrix::translate(way.x, way.y), |c| draw_mission_box(c, tip, area, &text));
}

/// The nearest place for a box, for its top left. It moves aside, and down.
fn into(area: Rect, room: Rect, taken: &[Rect]) -> Point {
    let x = area.x.min(room.right() - area.w).max(room.x);
    let mut y = area.y.min(room.bottom() - area.h).max(room.y);
    for other in taken.iter().filter(|t| t.w > 0.0) {
        if Rect::new(x, y, area.w, area.h).intersects(other.inflate(4.0)) {
            y = other.bottom() + 4.0;
        }
    }
    Point::new(x, y)
}

fn draw_mission_box(c: &mut Canvas, tip: Point, area: Rect, text: &Text) {
    let fill = Color::hex("#16355C");
    c.rect(Color::hex("#301F4F8F"), None, area.translate(Point::new(0.0, 3.0)), 14.0, 14.0);
    c.rect(fill, None, area, 14.0, 14.0);
    c.with_transform(Matrix::translate(tip.x, tip.y), |c| c.polygon(fill, None, &[Point::new(-8.0, -10.0), Point::new(8.0, -10.0), Point::new(0.0, 0.0)]));
    c.text(text, Point::new(area.x + 14.0, area.center().y - text.height() / 2.0));
}

/// The box without its tail.
pub fn area(tip: Point, action: &str, asking: bool) -> Rect {
    area_of(tip, text(action, asking).as_ref())
}

fn area_of(tip: Point, text: Option<&Text>) -> Rect {
    let width = (text.map_or(0.0, |t| t.width()) + 22.0).max(46.0);
    Rect::new(tip.x - width / 2.0, tip.y - 9.0 - HEIGHT, width, HEIGHT)
}

fn text(action: &str, asking: bool) -> Option<Text> {
    let mono = |text: &str| Text::mono(text, 14.5, INK, Weight::Bold, MAX_TEXT);
    match (action, asking) {
        ("", _) => None,
        (_, true) => Some(mono(&format!("{action}?"))),
        _ => Some(mono(action)),
    }
}

/// `tip`: where the tail points, just above the head.
pub fn draw(c: &mut Canvas, tip: Point, action: &str, asking: bool, time: f64) {
    let text = text(action, asking);
    let area = area_of(tip, text.as_ref());
    let fill = Color::hex("#FFF6D6");
    let outline = paint::pen(if asking { Color::hex("#C2410C") } else { INK }, 2.0).round_join();

    c.rect(fill, Some(outline), area, 12.0, 12.0);
    let (left, right) = (Point::new(tip.x - 7.0, area.bottom()), Point::new(tip.x + 7.0, area.bottom()));
    // The tail first covers the outline of the box, then gets its own on two sides.
    const TAIL: [Point; 5] = [Point::new(-6.0, -11.0), Point::new(6.0, -11.0), Point::new(7.0, -9.0), Point::new(0.0, 0.0), Point::new(-7.0, -9.0)];
    c.with_transform(Matrix::translate(tip.x, tip.y), |c| c.polygon(fill, None, &TAIL));
    c.line(outline, left, tip);
    c.line(outline, tip, right);

    let middle = area.center();
    // From the middle of the bubble to that of the dots, from one dot to the next, and their size
    let (mut right, mut step, mut size) = (0.0, 10.0, 2.8);
    if let Some(mut text) = text {
        let left = middle.x - text.width() / 2.0;
        // Its dots are drawn below.
        let moves = [TESTING, PLANNING].contains(&action);
        if moves {
            let word = action.trim_end_matches('.');
            (right, step, size) = (30.0 + 4.4 * (word.len() - 7) as f64, 7.5, 2.1);
            text = Text::mono(word, 14.5, INK, Weight::Bold, MAX_TEXT);
        }
        c.text(&text, Point::new(left, middle.y - text.height() / 2.0));
        if !moves {
            return;
        }
    }
    for i in 0..3 {
        let n = i as f64;
        c.ellipse(INK, None, middle + Point::new(right + (n - 1.0) * step, right * 0.1 + (time * 5.0 - n * 0.9).sin() * 3.0), size, size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_stays_in_the_window_and_leaves_the_small_claude_alone() {
        let room = Rect::new(8.0, 96.0, 600.0, 400.0);
        let small_claude = [Rect::new(24.0, 102.0, 56.0, 64.0), Rect::new(89.0, 108.0, 300.0, 38.0)];
        let place = |x: f64, y: f64, taken: &[Rect]| {
            let at = into(Rect::new(x, y, 120.0, 34.0), room, taken);
            (at.x, at.y)
        };
        assert_eq!((200.0, 300.0), place(200.0, 300.0, &small_claude));
        assert_eq!((8.0, 96.0), place(-50.0, 20.0, &[]));
        assert_eq!((488.0, 462.0), place(590.0, 700.0, &[Rect::default(); 2]));
        assert_eq!((200.0, 150.0), place(200.0, 120.0, &small_claude));
        assert_eq!((450.0, 120.0), place(450.0, 120.0, &small_claude), "beside it is enough room");
    }
}
