//! A session that an error stopped: the red sign that spins above its head, bolts for eyes, and the card with the error.

use crate::paint::{self, WHITE};
use classroom_core::text;
use classroom_gfx::{Canvas, Color, Pen, Point, Rect, Size, Text, Weight};

pub const RED: Color = Color::hex("#D3142C");
const DARK: Color = Color::hex("#8E0C1F");
const ACCENT: Color = Color::hex("#C2255C");
/// How the sign turns, in radians per second.
const SPIN: f64 = 2.2;

/// `tip`: just above the head, like that of a speech bubble.
pub fn draw_sign(c: &mut Canvas, tip: Point, time: f64) {
    let middle = tip + Point::new(0.0, -25.0 + (time * 2.4).sin() * 4.0);
    let (side, front) = (time * SPIN).sin_cos();
    let glow = 0.5 + 0.5 * (time * 5.0).sin();
    c.ellipse(RED.with_alpha(0x14 + (glow * 5.0).round() as u8 * 6), None, middle + Point::new(0.0, 2.0), 33.0, 31.0);
    let triangle = |x: f64| [(0.0, -17.0), (19.0, 15.0), (-19.0, 15.0)].map(|p| middle + Point::new(x + p.0 * front, p.1));
    // Its thickness, from the far side to the near one.
    let near = side * 4.0 * if front < 0.0 { -1.0 } else { 1.0 };
    let edge = |color| Some(Pen::new(color, 7.0).round_join());
    for i in 0..4 {
        c.polygon(DARK, edge(DARK), &triangle(near * (i as f64 / 2.0 - 1.0)));
    }
    c.polygon(RED, edge(RED), &triangle(near));
    let width = front.abs();
    let x = middle.x + near;
    c.polygon(WHITE, None, &[(-3.2, -9.0), (3.2, -9.0), (1.8, 4.5), (-1.8, 4.5)].map(|p| Point::new(x + p.0 * width, middle.y + p.1)));
    c.ellipse(WHITE, None, Point::new(x, middle.y + 10.0), 2.7 * width, 2.7);
}

/// A flash of lightning in place of an eye. `up`: -1 if Y grows downwards, otherwise 1.
pub(crate) fn draw_bolt(c: &mut Canvas, at: Point, size: f64, narrow: f64, up: f64, t: f64) {
    const BOLT: [(f64, f64); 6] = [(0.35, 1.0), (-0.62, -0.12), (-0.08, -0.12), (-0.35, -1.0), (0.62, 0.16), (0.08, 0.16)];
    // It flickers now and then.
    let color = if (t * 11.0).sin() * (t * 4.3).sin() > 0.5 { Color::hex("#FFFBE0") } else { Color::hex("#FFD21F") };
    let pen = paint::pen(Color::hex("#3A0F2B"), 1.6).round_join();
    c.polygon(color, Some(pen), &BOLT.map(|p| at + Point::new(p.0 * size * narrow, p.1 * size * up)));
}

/// What the card of a stopped session offers. Without a button if nothing can be done from here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    pub hint: String,
    pub button: &'static str,
}

/// The card with the error, in the coordinates of the window: it has to be read and clicked at any zoom.
pub(crate) struct Card {
    pub area: Rect,
    pub button: Option<Rect>,
    tip: Point,
    lines: Vec<(Text, Point)>,
}

const WIDTH: f64 = 290.0;
const EDGE: f64 = 16.0;

impl Card {
    /// `tip`: above the head and the sign. `room`: where the card may be.
    pub fn new(tip: Point, error: &str, offer: &Offer, room: Rect) -> Card {
        let ink = Color::hex("#3A0F2B");
        let wide = WIDTH - 2.0 * EDGE;
        let mut lines = Vec::new();
        let mut y = EDGE - 3.0;
        let mut add = |text: Text, gap: f64| {
            let at = Point::new(EDGE, y);
            y += text.height() + gap;
            lines.push((text, at));
        };
        add(Text::new("Stopped by an error", 15.0, RED, Weight::Bold, wide), 4.0);
        // The whole text is in the details.
        add(Text::wrapped(&text::clean(error, 170), 13.5, ink, Weight::Medium, wide), 8.0);
        if !offer.hint.is_empty() {
            add(Text::wrapped(&text::clean(&offer.hint, 170), 12.5, Color::hex("#8A5A78"), Weight::Medium, wide), 8.0);
        }
        let label = (!offer.button.is_empty()).then(|| Text::new(offer.button, 14.0, WHITE, Weight::Bold, wide - 32.0));
        let button = label.as_ref().map(|label| Rect::new(EDGE, y + 2.0, label.width() + 32.0, 34.0));
        let height = button.map_or(y, |b| b.bottom() + 8.0) + EDGE - 8.0;
        let size = Size::new(WIDTH, height);
        let x = (tip.x - size.w / 2.0).min(room.right() - size.w).max(room.x);
        let y = (tip.y - 10.0 - size.h).min(room.bottom() - size.h).max(room.y);
        let corner = Point::new(x, y);
        if let (Some(label), Some(b)) = (label, button) {
            let at = Point::new(b.center().x - label.width() / 2.0, b.center().y - label.height() / 2.0);
            lines.push((label, at));
        }
        lines.iter_mut().for_each(|line| line.1 += corner);
        Card { area: Rect::new(x, y, size.w, size.h), button: button.map(|b| b.translate(corner)), tip, lines }
    }

    /// A little more than the card, so that the mouse can cross the gap to it.
    pub fn holds(&self, at: Point) -> bool {
        let a = self.area;
        Rect::new(a.x - 6.0, a.y - 6.0, a.w + 12.0, a.h + 18.0).contains(at)
    }

    /// On the straight way from the character to the card, which may lead past the character.
    pub fn is_on_the_way(&self, from: Point, at: Point) -> bool {
        let a = self.area;
        let near = if from.y > a.bottom() { a.bottom() } else if from.y < a.y { a.y } else { return false };
        let done = (at.y - from.y) / (near - from.y);
        let edge = |x: f64| from.x + (x - from.x) * done;
        (0.0..=1.0).contains(&done) && at.x >= edge(a.x) - 4.0 && at.x <= edge(a.right()) + 4.0
    }

    pub fn draw(&self, c: &mut Canvas, over_button: bool) {
        let pen = paint::pen(RED, 2.0).round_join();
        c.rect(Color::hex("#30A0205F"), None, self.area.translate(Point::new(0.0, 4.0)), 14.0, 14.0);
        c.rect(WHITE, Some(pen), self.area, 14.0, 14.0);
        let (x, y) = (self.tip.x, self.area.bottom());
        // Only if it stands right above the head.
        if (self.tip.y - 10.0 - y).abs() < 1.0 && x > self.area.x + 24.0 && x < self.area.right() - 24.0 {
            c.polygon(WHITE, None, &[Point::new(x - 8.0, y - 2.0), Point::new(x + 8.0, y - 2.0), Point::new(x, y + 9.0)]);
            c.line(pen, Point::new(x - 8.0, y), Point::new(x, y + 9.0));
            c.line(pen, Point::new(x, y + 9.0), Point::new(x + 8.0, y));
        }
        if let Some(button) = self.button {
            c.rect(if over_button { Color::hex("#A81C4D") } else { ACCENT }, None, button, 10.0, 10.0);
        }
        for (text, at) in &self.lines {
            c.text(text, *at);
        }
    }
}
