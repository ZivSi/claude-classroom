//! One bar per session: when it worked, and when it waited for the person.

use crate::ui::node::{INK, MUTED};
use classroom_core::time::{local, local_offset};
use classroom_core::{SpanKind, Time, TimelineRow, DAY, MINUTE, SECOND};
use classroom_gfx::{Canvas, Color, Pen, Point, Rect, Text, Weight};
use std::sync::Arc;

pub const WORKING: Color = Color::hex("#5B84EE");
pub const WAITING: Color = Color::hex("#EE7B30");
pub const OPEN: Color = Color::hex("#F6D9E2");
const NAMES: f64 = 170.0;
const ROW: f64 = 40.0;
const BAR: f64 = 18.0;
const HEAD: f64 = 26.0;
const TOTALS: f64 = 120.0;

#[derive(Default)]
pub struct TimelineView {
    rows: Vec<TimelineRow>,
    from: Time,
    to: Time,
    pointer: Option<Point>,
    pub width: f64,
}

impl TimelineView {
    pub fn show(&mut self, rows: Vec<TimelineRow>, from: Time, to: Time) {
        (self.rows, self.from, self.to) = (rows, from, to);
    }

    pub fn height(&self) -> f64 {
        HEAD + self.rows.len().max(1) as f64 * ROW
    }

    fn space(&self) -> f64 {
        (self.width - NAMES - TOTALS).max(50.0)
    }

    fn x(&self, time: Time) -> f64 {
        NAMES + ((time - self.from) as f64 / (self.to - self.from).max(1) as f64).clamp(0.0, 1.0) * self.space()
    }

    pub fn draw(&self, c: &mut Canvas) {
        let (width, height) = (self.width, self.height());
        c.fill_rect(Color::WHITE, Rect::new(0.0, 0.0, width, height));
        // Full hours, or parts of them, as many as there is room for.
        let length = (self.to - self.from).max(1) as f64;
        let step = [10, 15, 30, 60, 120].into_iter().map(|m| m * MINUTE).find(|s| self.space() / (length / *s as f64) > 54.0).unwrap_or(180 * MINUTE);
        let line = Pen::new(Color::hex("#F3E3E9"), 1.0);
        // From midnight on
        let offset = local_offset(self.from);
        let midnight = (self.from + offset).div_euclid(DAY) * DAY - offset;
        let mut at = midnight + (self.from - midnight + step - 1).div_euclid(step) * step;
        while at <= self.to {
            let x = self.x(at).round() + 0.5;
            c.line(line, Point::new(x, HEAD - 4.0), Point::new(x, height));
            // The clock that was valid at midnight, as the lines are
            let minutes = (at + offset).rem_euclid(DAY) / MINUTE;
            let text = Text::new(&format!("{:02}:{:02}", minutes / 60, minutes % 60), 11.5, MUTED, Weight::Regular, 60.0);
            if x + text.width() / 2.0 < width {
                c.text(&text, Point::new(x - text.width() / 2.0, 2.0));
            }
            at += step;
        }
        let seen = c.visible();
        for (i, row) in self.rows.iter().enumerate() {
            let top = HEAD + i as f64 * ROW;
            if top > seen.bottom() || top + ROW < seen.y {
                continue;
            }
            if self.pointer.is_some_and(|p| p.y >= top && p.y < top + ROW) {
                c.rect(Color::hex("#60FFE9EE"), None, Rect::new(0.0, top, width, ROW), 8.0, 8.0);
            }
            c.text(&Text::new(&row.project, 13.5, INK, Weight::SemiBold, NAMES - 16.0), Point::new(8.0, top + 3.0));
            c.text(&Text::new(&row.account, 11.0, MUTED, Weight::Regular, NAMES - 16.0), Point::new(8.0, top + 20.0));
            let y = top + (ROW - BAR) / 2.0;
            // What matters most comes last, on top. A short wait stays visible.
            for (kind, color, inset, least) in [(SpanKind::Open, OPEN, 5.0, 1.0), (SpanKind::Working, WORKING, 0.0, 2.5), (SpanKind::Waiting, WAITING, 0.0, 2.5)] {
                for span in row.spans.iter().filter(|s| s.kind == kind) {
                    let left = self.x(span.from);
                    let wide = f64::max(least, self.x(span.to) - left);
                    let round = f64::min(4.0, wide / 2.0);
                    c.rect(color, None, Rect::new(left, y + inset, wide, BAR - inset * 2.0), round, round);
                }
            }
            let at = width - TOTALS + 14.0;
            let total = |kind, what: &str, color| Text::new(&format!("{} {what}", short(row.total(kind, self.from))), 11.5, color, Weight::SemiBold, TOTALS - 14.0);
            c.text(&total(SpanKind::Working, "worked", Color::hex("#2457D6")), Point::new(at, top + 4.0));
            c.text(&total(SpanKind::Waiting, "waited", Color::hex("#B4470F")), Point::new(at, top + 20.0));
        }
    }

    fn row_at(&self, p: Point) -> Option<&TimelineRow> {
        if p.y < HEAD { None } else { self.rows.get(((p.y - HEAD) / ROW) as usize) }
    }

    /// Whose row this is.
    pub fn key_at(&self, p: Point) -> Option<Arc<str>> {
        self.row_at(p).map(|r| r.key.clone())
    }

    /// Returns whether it moved to somewhere else.
    pub fn point(&mut self, p: Option<Point>) -> bool {
        std::mem::replace(&mut self.pointer, p) != p
    }

    /// What is under the mouse, or None.
    pub fn describe(&self) -> Option<String> {
        let p = self.pointer?;
        let row = self.row_at(p)?;
        if p.x < NAMES || p.x > NAMES + self.space() {
            return Some(format!("{}  ·  click for details", row.project));
        }
        let distance = |from: Time, to: Time| (p.x - (self.x(from) + self.x(to)) / 2.0).abs();
        let near = row
            .spans
            .iter()
            .filter(|s| p.x >= self.x(s.from) - 3.0 && p.x <= self.x(s.to).max(self.x(s.from) + 2.0) + 3.0)
            .min_by(|a, b| (a.kind == SpanKind::Open).cmp(&(b.kind == SpanKind::Open)).then(distance(a.from, a.to).total_cmp(&distance(b.from, b.to))));
        let Some(near) = near else { return Some(format!("{}  ·  not open, or the app was off", row.project)) };
        let what = match near.kind {
            SpanKind::Working => "worked",
            SpanKind::Waiting => "waited for you",
            SpanKind::Open => "was open with nothing to do",
        };
        let end = if self.to - near.to < 30 * SECOND { "now".to_owned() } else { clock(near.to) };
        Some(format!("{} {what} from {} to {end} ({})", row.project, clock(near.from), short(near.to - near.from)))
    }
}

/// The time of day.
pub fn clock(time: Time) -> String {
    let at = local(time);
    format!("{:02}:{:02}", at.hour, at.minute)
}

fn short(ms: i64) -> String {
    let minutes = ms / MINUTE;
    if minutes < 1 {
        format!("{} s", ms / SECOND)
    } else if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {} min", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use classroom_core::{Span, HOUR};

    #[test]
    fn describes_what_is_under_the_mouse() {
        let key: Arc<str> = "a".into();
        let span = |kind, from, to| Span { key: key.clone(), kind, from: from * MINUTE, to: to * MINUTE };
        let row = TimelineRow { key: key.clone(), project: "blog".into(), account: "Work".into(), spans: vec![span(SpanKind::Open, 0, 30), span(SpanKind::Waiting, 30, 31)] };
        let mut view = TimelineView { width: 890.0, ..Default::default() };
        view.show(vec![row], 0, HOUR);
        assert_eq!(view.height(), 66.0);
        assert_eq!(view.describe(), None);
        view.point(Some(Point::new(10.0, 30.0)));
        assert_eq!(view.describe().unwrap(), "blog  ·  click for details");
        // The open part ends here too, but the short wait matters more.
        view.point(Some(Point::new(470.0, 40.0)));
        assert!(view.describe().unwrap().starts_with("blog waited for you from "));
        view.point(Some(Point::new(700.0, 40.0)));
        assert!(view.describe().unwrap().ends_with("not open, or the app was off"));
        view.point(Some(Point::new(700.0, 90.0)));
        assert_eq!(view.describe(), None);
        assert_eq!(view.key_at(Point::new(1.0, 30.0)).as_deref(), Some("a"));
        assert_eq!(view.key_at(Point::new(1.0, 3.0)), None);
    }

    #[test]
    fn writes_durations() {
        assert_eq!(short(59_999), "59 s");
        assert_eq!(short(61_000), "1 min");
        assert_eq!(short(HOUR + 5 * MINUTE), "1 h 5 min");
    }
}
