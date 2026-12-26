//! What a team works with: one big screen, and a keyboard with a mouse for each of them.

use crate::computer::{share, Shared};
use crate::iso::{p3, Camera, Outline, Sprite};
use crate::paint::{self, WHITE};
use classroom_core::SessionStatus;
use classroom_gfx::{Brush, Canvas, Color, Matrix, Pen, Point, Rect};
use std::cell::RefCell;
use std::rc::Rc;

/// A keyboard and a mouse, with their origin on the table in front of their owner.
pub struct DeskKit {
    /// All of one size and colour share it.
    picture: Rc<(Color, f64, Sprite)>,
}

thread_local! {
    static KITS: Shared<(Color, f64, Sprite)> = const { RefCell::new(Vec::new()) };
    /// From the front and from behind.
    static SCREENS: (Sprite, Sprite) = (build_screen(WIDTH, HIGH), build_screen(BACK_WIDTH, BACK_HIGH));
}

impl DeskKit {
    pub fn new(color: Color, size: f64) -> DeskKit {
        DeskKit { picture: KITS.with(|known| share(known, |k| k.0 == color && k.1 == size, || (color, size, build_kit(color, size)))) }
    }

    pub fn draw(&self, c: &mut Canvas, camera: Camera) {
        self.picture.2.draw(c, camera);
    }
}

fn build_kit(color: Color, s: f64) -> Sprite {
    let mut picture = Sprite::new();
    picture.slab(-27.0 * s, -7.0 * s, 3.0, 40.0 * s, 15.0 * s, 3.0, 3.0, Color::hex("#ECE7F0"));
    for row in 0..3 {
        let keys = Outline::flat(-24.5 * s, (-5.0 + row as f64 * 4.3) * s, 3.0, 35.0 * s, 2.8 * s, 1.0);
        picture.mark(keys, p3(0.0, 0.0, 1.0), if row == 1 { paint::shade(color, -0.1) } else { Color::hex("#8A8096") });
    }
    picture.slab(21.0 * s, -7.0 * s, 5.0, 11.0 * s, 15.0 * s, 5.0, 5.0 * s, color);
    picture
}

const WIDTH: f64 = 132.0;
const LOW: f64 = 9.0;
const HIGH: f64 = 66.0;
/// From behind it is lower, so that it does not hide faces, keyboards and mice.
const BACK_WIDTH: f64 = 104.0;
const BACK_HIGH: f64 = 42.0;

fn build_screen(width: f64, high: f64) -> Sprite {
    let mut picture = Sprite::new();
    picture.slab(-24.0, -10.0, 3.0, 48.0, 24.0, 3.0, 6.0, Color::hex("#C9C1D1"));
    picture.bar(p3(0.0, 4.0, 3.0), p3(0.0, 4.0, 22.0), 8.0, Color::hex("#A99FB5"));
    picture.box_(-width / 2.0, 2.0, LOW, width, 5.0, high - LOW, 6.0, Color::hex("#4B4258"));
    picture
}

/// The big screen that a session shares with its subagents, with its origin on the table. They sit on the -Y side.
/// Everybody's mouse pointer moves over it in their own colour.
pub fn draw_screen(c: &mut Canvas, camera: Camera, status: SessionStatus, time: f64, team: &[Color]) {
    let behind = camera.facing(p3(0.0, 1.0, 0.0)) > 0.0;
    SCREENS.with(|(front, back)| if behind { back } else { front }.draw(c, camera));
    if behind {
        // From behind: a light, as on the small computers.
        let light = match status {
            SessionStatus::NeedsYou => Color::hex("#FF7A2F"),
            SessionStatus::Failed => crate::failure::RED,
            _ => WHITE,
        };
        let size = 5.0 + (time * 5.0).sin() * 0.8;
        camera.draw_spot(c, light, p3(0.0, 2.0, (LOW + BACK_HIGH) / 2.0), size, size);
        return;
    }
    // X is reversed, because they look at this side.
    c.with_transform(camera.surface(-3.0, true), |c| {
        c.fill_rect(Color::hex("#1D2A4D"), Rect::new(-62.0, LOW + 4.0, 124.0, HIGH - LOW - 8.0));
        // One piece of work that everybody writes on, each line in the colour of its author.
        const LINES: i64 = 8;
        let scroll = time * 1.1;
        let part = scroll - scroll.floor();
        for i in 0..LINES {
            let line = (scroll.floor() as i64).clamp(0, 1 << 40) + i;
            let z = HIGH - 9.0 - (i as f64 - part) * 6.0;
            if !(LOW + 6.0..=HIGH - 7.0).contains(&z) {
                continue;
            }
            let mut x = -56.0 + (line * 13 % 3 * 6) as f64;
            for piece in 0..3 {
                let length = (12 + (line * 37 + piece * 23) % 22) as f64;
                if let Some(color) = team.get((line * 5 + piece) as usize % team.len().max(1)) {
                    c.fill_rect(*color, Rect::new(x, z, length, 2.6));
                }
                x += length + 4.0;
            }
        }
    });
    for (i, color) in team.iter().enumerate() {
        // Pointers wander, stop and click.
        let n = i as f64;
        let t = time * 0.55 + n * 2.4;
        let x = (t * 1.3 + n).sin() * 34.0 + (t * 2.9).sin() * 16.0;
        let z = (LOW + HIGH) / 2.0 + (t * 1.7 + n * 1.3).cos() * 18.0;
        let tip = camera.project(p3(-x, -3.0, z));
        if t * 2.0 % 3.0 < 0.35 {
            c.ellipse(Brush::None, Some(paint::pen(*color, 1.6)), tip, 6.0, 6.0);
        }
        const POINTER: [Point; 4] = [Point::new(0.0, 0.0), Point::new(0.0, 12.0), Point::new(3.0, 9.0), Point::new(8.0, 9.0)];
        c.with_transform(Matrix::translate(tip.x, tip.y), |c| c.polygon(*color, Some(Pen::new(WHITE, 1.2).round_join()), &POINTER));
    }
}
