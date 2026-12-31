//! The tiny laptop in front of each figure, with its origin on the table. Its user sits on the -Y side and sees
//! the screen; the others see the lid. The lid's light and the screen follow the status.

use crate::figure::is_asleep;
use crate::iso::{p3, Camera, Outline, Sprite};
use crate::paint::{self, WHITE};
use classroom_core::SessionStatus;
use classroom_gfx::{Canvas, Color, Point, Rect};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

const WIDTH: f64 = 50.0;
const DEPTH: f64 = 30.0;
/// The lid is a little higher when its screen shows, and lower when it would hide hands.
const SCREEN_HEIGHT: f64 = 30.0;
const LID_HEIGHT: f64 = 24.0;

struct Case {
    color: Color,
    from_user: Sprite,
    from_lid: Sprite,
    held: Sprite,
}

pub struct Computer {
    /// All computers of one colour share it.
    case: Rc<Case>,
    phase: f64,
}

/// What exists right now, so that things that look the same can be shared.
pub(crate) type Shared<T> = RefCell<Vec<Weak<T>>>;

pub(crate) fn share<T>(known: &Shared<T>, is_it: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> Rc<T> {
    let mut known = known.borrow_mut();
    if let Some(found) = known.iter().filter_map(Weak::upgrade).find(|k| is_it(k)) {
        return found;
    }
    known.retain(|k| k.strong_count() > 0);
    let new = Rc::new(make());
    known.push(Rc::downgrade(&new));
    new
}

thread_local! {
    static CASES: Shared<Case> = const { RefCell::new(Vec::new()) };
}

fn build(color: Color, height: f64) -> Sprite {
    let mut s = Sprite::new();
    s.slab(-WIDTH / 2.0, -DEPTH / 2.0, 4.0, WIDTH, DEPTH, 4.0, 4.0, Color::hex("#D9D3DE"));
    s.mark(Outline::flat(-20.0, -9.0, 4.0, 40.0, 14.0, 2.0), p3(0.0, 0.0, 1.0), Color::hex("#5B5266")); // Keyboard
    s.box_(-WIDTH / 2.0, DEPTH / 2.0 + 3.0, 2.0, WIDTH, 3.0, height, 4.0, paint::shade(color, -0.05));
    s
}

fn build_held(color: Color) -> Sprite {
    let mut s = Sprite::new();
    s.box_(-WIDTH / 2.0, -3.0, 0.0, WIDTH, 3.0, DEPTH, 4.0, Color::hex("#D9D3DE"));
    s.box_(-WIDTH / 2.0, 0.0, 0.0, WIDTH, 3.0, DEPTH, 4.0, paint::shade(color, -0.05));
    s
}

impl Computer {
    pub fn new(color: Color, phase: f64) -> Computer {
        let make = || Case { color, from_user: build(color, SCREEN_HEIGHT), from_lid: build(color, LID_HEIGHT), held: build_held(color) };
        Computer { case: CASES.with(|known| share(known, |k| k.color == color, make)), phase }
    }

    /// Closed and upright, in the hand of its user. The origin is at its lower edge.
    pub(crate) fn draw_held(&self, c: &mut Canvas, camera: Camera) {
        self.case.held.draw(c, camera);
    }

    pub fn draw(&self, c: &mut Canvas, camera: Camera, status: SessionStatus, waits: bool, time: f64) {
        let lid = camera.facing(p3(0.0, 1.0, 0.0)) > 0.0;
        if lid { &self.case.from_lid } else { &self.case.from_user }.draw(c, camera);
        let t = time + self.phase;
        if lid {
            let light = match status {
                SessionStatus::NeedsYou => Color::hex("#FF7A2F"),
                SessionStatus::Failed => Color::hex("#FF3B4E"),
                SessionStatus::Finished => Color::hex("#7BE08A"),
                SessionStatus::Working => WHITE,
                _ => Color::hex("#50FFFFFF"),
            };
            let size = if status == SessionStatus::Working { 4.2 + (t * 5.0).sin() * 0.7 } else { 4.2 };
            camera.draw_spot(c, light, p3(0.0, DEPTH / 2.0 + 3.0, 14.0), size, size);
            return;
        }
        // X is reversed, because the user looks at this side.
        c.with_transform(camera.surface(DEPTH / 2.0, true), |c| if waits { draw_waiting(c, t) } else { draw_screen(c, status, t) });
    }
}

/// A bar that fills again and again: something goes on, but its user does nothing.
fn draw_waiting(c: &mut Canvas, t: f64) {
    c.fill_rect(Color::hex("#12403C"), Rect::new(-21.0, 5.0, 42.0, SCREEN_HEIGHT - 6.0));
    c.fill_rect(Color::hex("#2B6A64"), Rect::new(-15.0, 14.0, 30.0, 5.0));
    c.fill_rect(Color::hex("#7BE0D2"), Rect::new(-15.0, 14.0, 30.0 * (t / 4.0).fract(), 5.0));
}

fn draw_screen(c: &mut Canvas, status: SessionStatus, t: f64) {
    let quad = |c: &mut Canvas, x: f64, z: f64, w: f64, h: f64, color: Color| {
        if w > 0.0 {
            c.fill_rect(color, Rect::new(x, z, w, h));
        }
    };
    let back = match status {
        _ if is_asleep(status) => Color::hex("#2A2433"),
        SessionStatus::NeedsYou => Color::hex("#C2410C"),
        SessionStatus::Failed => Color::hex("#A80F24"),
        SessionStatus::Finished => Color::hex("#1C6B3A"),
        _ => Color::hex("#1D2A4D"),
    };
    quad(c, -21.0, 5.0, 42.0, SCREEN_HEIGHT - 6.0, back);
    match status {
        SessionStatus::Working => {
            // Lines of code that scroll up as they are typed.
            const COLORS: [Color; 4] = [Color::hex("#8FD3FF"), Color::hex("#FFD37A"), Color::hex("#A6E88F"), Color::hex("#F7A8D0")];
            let scroll = t * 1.6;
            let part = scroll - scroll.floor();
            for i in 0..5 {
                let line = (scroll.floor() as i64).clamp(0, 1 << 40) + i;
                let z = 24.0 - (i as f64 - part) * 4.4;
                if !(7.0..=26.0).contains(&z) {
                    continue;
                }
                let mut length = (9 + line * 37 % 22) as f64;
                // The last line is still being written.
                if i == 4 {
                    length = (length * part).trunc();
                }
                quad(c, (-18 + line * 13 % 3 * 3) as f64, z, length, 2.0, COLORS[(line % 4) as usize]);
            }
        }
        SessionStatus::NeedsYou | SessionStatus::Failed if t % 1.0 < 0.6 => {
            quad(c, -1.8, 13.0, 3.6, 12.0, WHITE);
            quad(c, -1.8, 8.0, 3.6, 3.2, WHITE);
        }
        SessionStatus::Finished => {
            let pen = paint::round_pen(WHITE, 3.0);
            c.line(pen, Point::new(-7.0, 16.0), Point::new(-2.0, 11.0));
            c.line(pen, Point::new(-2.0, 11.0), Point::new(8.0, 23.0));
        }
        _ => {}
    }
}
