//! What a robot does right now, for its label, and what it was started for, over its head.

use classroom_core::{Session, Time};
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Text, Weight};

/// How far the sign of an error pushes the label up.
pub const SPACE: f64 = 50.0;
/// Instead of an action, for whoever runs tests.
pub const TESTING: &str = "testing";
/// The same for whoever makes a plan and does nothing else right now.
pub const PLANNING: &str = "planning";
/// For whoever waits for a command in the background.
pub const WAITING: &str = "Waiting";

/// What the label of somebody at work says. Empty: only that it works.
pub(crate) fn words(session: &Session, now: Time) -> &str {
    match session.action_at(now) {
        _ if session.is_waiting(now) => WAITING,
        _ if session.is_testing(now) => TESTING,
        "" if session.is_planning(now) => PLANNING,
        action => action,
    }
}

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
