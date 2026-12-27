//! Who worked how long: the face and the name of each character, and one bar with the time it worked and the time it waited for the person.

use crate::ui::node::{INK, MUTED};
use classroom_core::time::local;
use classroom_core::{duration, Share, Time, SECOND};
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Text, Weight};
use classroom_scene::figure::FigureTheme;
use classroom_scene::figure_preview::FigurePreview;
use std::sync::Arc;

pub const WORKED: Color = Color::hex("#5B84EE");
pub const WAITED: Color = Color::hex("#EE7B30");
const ROW: f64 = 58.0;
const BAR: f64 = 16.0;
/// Below the name.
const BAR_TOP: f64 = 31.0;
/// Where the bars begin, and what stays free for the numbers after them.
const LEFT: f64 = 66.0;
const RIGHT: f64 = 130.0;

#[derive(Default)]
pub struct TimelineView {
    rows: Vec<(Share, FigurePreview)>,
    /// For each row: whether it is still in the room, and has a card.
    here: Vec<bool>,
    pointer: Option<Point>,
    pub width: f64,
}

impl TimelineView {
    pub fn show(&mut self, shares: Vec<Share>, theme: FigureTheme, is_here: impl Fn(&str) -> bool) {
        self.here = shares.iter().map(|s| is_here(&s.key)).collect();
        self.rows = shares.into_iter().map(|s| (FigurePreview::of(theme, &s.key), s)).map(|(face, s)| (s, face)).collect();
    }

    pub fn height(&self) -> f64 {
        self.rows.len().max(1) as f64 * ROW
    }

    pub fn draw(&self, c: &mut Canvas) {
        let width = self.width;
        c.fill_rect(Color::WHITE, Rect::new(0.0, 0.0, width, self.height()));
        if self.rows.is_empty() {
            c.text(&Text::new("Nobody has worked in this time.", 14.0, MUTED, Weight::Regular, width), Point::new(8.0, 18.0));
        }
        // The longest bar has all the room, and the others are as long beside it as their time is.
        let longest = self.rows.iter().map(|(s, _)| s.worked + s.waited).max().unwrap_or(0).max(1) as f64;
        let space = (width - LEFT - RIGHT).max(50.0);
        let seen = c.visible();
        for (i, (share, face)) in self.rows.iter().enumerate() {
            let top = i as f64 * ROW;
            if top > seen.bottom() || top + ROW < seen.y {
                continue;
            }
            if self.row_at(self.pointer) == Some(i) && self.here[i] {
                c.rect(Color::hex("#60FFE9EE"), None, Rect::new(0.0, top, width, ROW), 10.0, 10.0);
            }
            c.with_transform(Matrix::translate(8.0, top + (ROW - FigurePreview::FACE) / 2.0), |c| face.draw_face(c));
            c.text(&Text::new(&share.name, 13.5, INK, Weight::SemiBold, space), Point::new(LEFT, top + 8.0));
            let mut x = LEFT;
            for (time, color) in [(share.worked, WORKED), (share.waited, WAITED)] {
                // A short wait stays visible.
                if time >= SECOND {
                    let wide = f64::max(4.0, time as f64 / longest * space);
                    c.rect(color, None, Rect::new(x, top + BAR_TOP, wide, BAR), f64::min(5.0, wide / 2.0), f64::min(5.0, wide / 2.0));
                    x += wide + 2.0;
                }
            }
            let waited = share.waited >= SECOND;
            let mut say = |words: &str, size, color, weight, y| c.text(&Text::new(words, size, color, weight, RIGHT - 16.0), Point::new(width - RIGHT + 16.0, top + y));
            say(&duration(share.worked), 16.0, INK, Weight::SemiBold, if waited { 9.0 } else { 18.0 });
            if waited {
                say(&format!("waited {}", duration(share.waited)), 12.0, MUTED, Weight::Regular, 32.0);
            }
        }
    }

    fn row_at(&self, p: Option<Point>) -> Option<usize> {
        p.filter(|p| p.y >= 0.0).map(|p| (p.y / ROW) as usize).filter(|i| *i < self.rows.len())
    }

    /// Whose row this is. None also for somebody who has left.
    pub fn key_at(&self, p: Point) -> Option<Arc<str>> {
        self.row_at(Some(p)).filter(|i| self.here[*i]).and_then(|i| self.rows.get(i)).map(|(s, _)| s.key.clone())
    }

    /// Returns whether it moved to somewhere else.
    pub fn point(&mut self, p: Option<Point>) -> bool {
        std::mem::replace(&mut self.pointer, p) != p
    }

    /// Who is under the mouse, or None.
    pub fn describe(&self) -> Option<String> {
        let i = self.row_at(self.pointer)?;
        let (share, _) = self.rows.get(i)?;
        let more = if self.here[i] { "Click for details." } else { "It has left the room." };
        Some(format!("{}: worked {}, waited {} for you. {more}", share.name, duration(share.worked), duration(share.waited)))
    }
}

/// The time of day.
pub fn clock(time: Time) -> String {
    let at = local(time);
    format!("{:02}:{:02}", at.hour, at.minute)
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::MINUTE;

    #[test]
    fn describes_who_is_under_the_mouse() {
        let mut view = TimelineView { width: 560.0, ..Default::default() };
        assert_eq!((view.height(), view.key_at(Point::new(1.0, 1.0))), (58.0, None));
        let share = |key: &str, worked| Share { key: key.into(), name: "blog".into(), worked: worked * MINUTE, waited: MINUTE };
        view.show(vec![share("a", 65), share("b", 3), share("c", 2)], FigureTheme::Pips, |key| key != "c");
        assert_eq!((view.height(), view.describe()), (174.0, None));
        view.point(Some(Point::new(10.0, 30.0)));
        assert_eq!(view.describe().unwrap(), "blog: worked 1 h 5 min, waited 1 min for you. Click for details.");
        assert_eq!(view.key_at(Point::new(1.0, 60.0)).as_deref(), Some("b"));
        // Somebody who has left has no card to show.
        view.point(Some(Point::new(10.0, 130.0)));
        assert_eq!(view.describe().unwrap(), "blog: worked 2 min, waited 1 min for you. It has left the room.");
        assert_eq!(view.key_at(Point::new(10.0, 130.0)), None);
        view.point(Some(Point::new(10.0, 190.0)));
        assert_eq!(view.describe(), None);
    }
}
