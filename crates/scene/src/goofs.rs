//! Goofs: small, squat and silly helpers with one big and one small eye, floppy ears, a toothy grin and something daft on the head.
//! Our own characters, on purpose not like any from a film.

use crate::figure::{Eyes, Face, Look, Picks, INK, SEAT_HEIGHT};
use crate::iso::{p3, Sprite};
use crate::paint::{self, WHITE};
use crate::{failure, figure, typing};
use classroom_core::SessionStatus;
use classroom_gfx::{Canvas, Color, Point, Rect};

/// Fur, what is on the head, and the colour of that
pub(crate) const CHOICES: [u32; 3] = [6, 4, 4];

const HEAD: f64 = 64.0;
const FRONT: f64 = 26.0;
const MOUTH: Color = Color::hex("#5A1F38");

pub(crate) fn build(picks: Picks) -> Look {
    const FUR: [Color; 6] =
        [Color::hex("#8C6BE8"), Color::hex("#2FB8A6"), Color::hex("#F27B5B"), Color::hex("#6FC04A"), Color::hex("#E86AA6"), Color::hex("#4E93EA")];
    const THINGS: [Color; 4] = [Color::hex("#E8503A"), Color::hex("#FFB62E"), Color::hex("#3D4C8F"), Color::hex("#F5F0E8")];
    let (body, accent) = (FUR[picks[0] % 6], THINGS[picks[2] % 4]);
    let mut look = Look::new(body, accent, Face::Goof);
    (look.sleeve, look.hand) = (paint::shade(body, -0.12), paint::shade(body, 0.3));

    look.torso.box_(-25.0, 16.0, SEAT_HEIGHT, 50.0, 34.0, 34.0, 15.0, paint::shade(body, -0.08));
    let head = &mut look.head;
    for side in [-1.0, 1.0] {
        // Ears that stick out and hang down at the end
        let tip = p3(side * 49.0, -2.0, HEAD + 29.0);
        head.bar(p3(side * 30.0, 0.0, HEAD + 38.0), tip, 12.0, body);
        head.bar(tip, p3(side * 52.0, -2.0, HEAD + 17.0), 10.0, paint::shade(body, 0.25));
    }
    head.box_(-34.0, FRONT, HEAD, 68.0, 50.0, 54.0, 24.0, body);
    head.panel(-23.0, FRONT, HEAD + 3.0, 46.0, 24.0, 12.0, paint::shade(body, 0.42)); // Muzzle
    wear(head, picks[1], accent);
    look
}

fn wear(head: &mut Sprite, thing: usize, color: Color) {
    const TOP: f64 = HEAD + 54.0;
    match thing {
        0 => {
            // A cap with a propeller
            head.box_(-15.0, 13.0, TOP - 3.0, 30.0, 26.0, 10.0, 8.0, color);
            head.bar(p3(0.0, 0.0, TOP + 7.0), p3(0.0, 0.0, TOP + 14.0), 3.0, INK);
            head.leaf(p3(-8.0, 0.0, TOP + 15.0), 8.0, 2.8, Color::hex("#4E93EA"));
            head.leaf(p3(8.0, 0.0, TOP + 15.0), 8.0, 2.8, Color::hex("#FFD35A"));
        }
        1 => {
            // A cooking pot, upside down
            head.box_(-19.0, 17.0, TOP - 7.0, 38.0, 34.0, 19.0, 4.0, color);
            head.bar(p3(19.0, 0.0, TOP + 1.0), p3(35.0, 0.0, TOP + 5.0), 4.5, INK);
        }
        2 => {
            // Three hairs
            for x in [-8.0, 0.0, 8.0] {
                head.bar(p3(x * 0.5, 0.0, TOP - 1.0), p3(x * 1.5, 0.0, TOP + 14.0 - x.abs() * 0.4), 3.0, INK);
            }
        }
        _ => {
            // A traffic cone
            head.slab(-17.0, -17.0, TOP + 1.0, 34.0, 34.0, 4.0, 5.0, color);
            head.cone(p3(0.0, 0.0, TOP + 1.0), 11.0, p3(2.0, 0.0, TOP + 27.0), color);
        }
    }
}

pub(crate) fn draw_face(c: &mut Canvas, face: &Eyes) {
    let (status, t) = (face.status, face.t);
    let pt = Point::new;
    let asleep = figure::is_asleep(status);
    c.with_transform(paint::raise(face.camera.surface(FRONT, false), HEAD), |c| {
        for (x, z, size) in [(-11.0, 35.0, 11.0), (12.5, 33.5, 7.5)] {
            if status == SessionStatus::Failed {
                failure::draw_bolt(c, pt(x, z), size * 1.4, 1.0, 1.0, t);
                continue;
            }
            // The eyes never blink together.
            let blink = (t + x * 0.02) % 4.3 < 0.14 || x > 0.0 && status == SessionStatus::Working && typing::at(t).winks;
            if asleep || blink {
                c.line(paint::round_pen(INK, 2.4), pt(x - size * 0.8, z), pt(x + size * 0.8, z));
                continue;
            }
            let size = if status == SessionStatus::NeedsYou { size * 1.15 } else { size };
            // Each eye wanders on its own when there is nothing to do.
            let look = match status {
                SessionStatus::Working => pt(figure::reading(t) * size * 0.35, -size * 0.35),
                SessionStatus::NeedsYou => pt(0.0, 0.0),
                SessionStatus::Finished => {
                    let to = figure::wondering(t + x * 0.03);
                    pt(to.x * size * 0.42, to.y * size * 0.42)
                }
                _ => pt((t * 0.7 + x).sin() * size * 0.35, (t * 0.5 + x).cos() * size * 0.25),
            };
            c.ellipse(WHITE, None, pt(x, z), size, size);
            c.ellipse(INK, None, pt(x, z) + look, size * 0.45, size * 0.45);
        }
        match status {
            SessionStatus::NeedsYou => {
                c.ellipse(MOUTH, None, pt(0.0, 14.0), 9.0, 8.0);
                c.rect(WHITE, None, Rect::new(-5.0, 17.0, 10.0, 4.0), 1.2, 1.2);
            }
            SessionStatus::Failed => c.line(paint::round_pen(MOUTH, 2.6), pt(-10.0, 12.0), pt(9.0, 15.0)),
            _ if asleep => c.line(paint::round_pen(MOUTH, 2.6), pt(-8.0, 14.0), pt(6.0, 14.0)),
            _ => {
                // A wide grin with two teeth, one longer than the other, and the tongue out at work
                c.rect(MOUTH, None, Rect::new(-15.0, 8.0, 30.0, 11.0), 5.5, 5.5);
                c.rect(WHITE, None, Rect::new(-7.0, 12.0, 6.0, 7.0), 1.5, 1.5);
                c.rect(WHITE, None, Rect::new(0.0, 14.0, 6.0, 5.0), 1.5, 1.5);
                if status == SessionStatus::Working {
                    c.ellipse(Color::hex("#FF7F98"), None, pt(9.0, 8.0), 4.6, 5.0);
                }
            }
        }
    });
}
