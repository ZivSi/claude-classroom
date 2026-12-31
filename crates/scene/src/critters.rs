//! Little blocky figures in a warm orange. An unofficial drawing. They all share that colour, so
//! each session gets its own shade, hat and scarf.

use crate::figure::{Eyes, Face, Look, Picks, INK, SEAT_HEIGHT};
use crate::iso::p3;
use crate::paint::{self, WHITE};
use classroom_gfx::{Canvas, Color, Point};
use std::f64::consts::PI;

const HEAD_Z: f64 = 72.0;
/// Shade, hat and scarf
pub(crate) const CHOICES: [u32; 3] = [3, 4, 6];

pub(crate) fn build(picks: Picks) -> Look {
    const SHADES: [Color; 3] = [Color::hex("#D97757"), Color::hex("#E08A68"), Color::hex("#C9653F")];
    const SCARVES: [Color; 6] =
        [Color::hex("#2F63E8"), Color::hex("#19A68A"), Color::hex("#F7C83E"), Color::hex("#9A35D6"), Color::hex("#F583B4"), Color::hex("#3A3340")];
    let (body, hat, accent) = (SHADES[picks[0] % 3], picks[1], SCARVES[picks[2] % 6]);
    let mut look = Look::new(body, accent, Face::Claude);
    (look.sleeve, look.hand) = (paint::shade(body, -0.18), body);

    for x in [-28.0, -12.0, 4.0, 20.0] {
        look.torso.box_(x, 5.0, SEAT_HEIGHT, 8.0, 10.0, 28.0, 1.5, paint::shade(body, -0.12));
    }
    let head = &mut look.head;
    head.box_(-47.0, 8.0, HEAD_Z + 20.0, 12.0, 16.0, 14.0, 2.0, body);
    head.box_(-38.0, 22.0, HEAD_Z, 76.0, 44.0, 54.0, 5.0, body);
    head.box_(38.0, 8.0, HEAD_Z + 20.0, 9.0, 16.0, 14.0, 2.0, body);
    // Scarf, front and back
    head.box_(-39.0, 24.0, HEAD_Z + 1.0, 78.0, 3.0, 10.0, 2.0, accent);
    head.box_(-39.0, -21.0, HEAD_Z + 1.0, 78.0, 3.0, 10.0, 2.0, accent);
    // A spark on the back
    let center = p3(0.0, -24.0, HEAD_Z + 32.0);
    for i in 0..8 {
        let a = i as f64 * PI / 4.0;
        head.bar(center, center + p3(a.cos() * 13.0, 0.0, a.sin() * 13.0), 4.0, Color::hex("#FFE9DD"));
    }
    const TOP: f64 = HEAD_Z + 54.0;
    match hat {
        0 => {
            // Party hat
            head.cone(p3(0.0, 0.0, TOP), 14.0, p3(0.0, 0.0, TOP + 27.0), accent);
            head.ball(p3(0.0, 0.0, TOP + 27.0), 4.5, WHITE);
        }
        1 => {
            // Top hat
            head.slab(-22.0, -18.0, TOP + 3.0, 44.0, 34.0, 3.0, 12.0, accent);
            head.box_(-14.0, 10.0, TOP + 3.0, 28.0, 24.0, 18.0, 3.0, accent);
        }
        2 => {
            // A sprout
            head.bar(p3(0.0, 0.0, TOP), p3(0.0, 0.0, TOP + 14.0), 3.5, Color::hex("#3F8F4F"));
            head.leaf(p3(-7.0, 0.0, TOP + 17.0), 8.0, 4.5, Color::hex("#5DBB63"));
            head.leaf(p3(7.0, 0.0, TOP + 17.0), 8.0, 4.5, Color::hex("#7BD07F"));
        }
        _ => {}
    }
    look
}

/// The teacher is one of them in a dark suit, with a white shirt and a purple tie.
pub(crate) fn teacher() -> Look {
    const SKIN: Color = Color::hex("#D97757");
    const SUIT: Color = Color::hex("#2E3650");
    const LAPEL: Color = Color::hex("#46517A");
    const TIE: Color = Color::hex("#7C3AED");
    /// A smaller head than the others, so that the suit has room.
    const CHIN: f64 = HEAD_Z + 11.0;
    /// Where the jacket ends, its height, and its front.
    const FOOT: f64 = SEAT_HEIGHT - 8.0;
    const HIGH: f64 = CHIN - FOOT + 2.0;
    const FRONT: f64 = 19.0;
    let mut look = Look::new(SKIN, TIE, Face::Teacher);
    (look.sleeve, look.hand) = (SUIT, SKIN);
    let ahead = p3(0.0, 1.0, 0.0);
    let flat = |points: &[(f64, f64)]| points.iter().map(|(x, z)| p3(*x, FRONT, FOOT + z)).collect::<Vec<_>>();
    look.torso.box_(-33.0, FRONT, FOOT, 66.0, 36.0, HIGH, 9.0, SUIT);
    look.torso.mark(flat(&[(-17.0, HIGH), (17.0, HIGH), (0.0, 5.0)]), ahead, WHITE);
    for side in [-1.0, 1.0] {
        look.torso.mark(flat(&[(side * 14.0, HIGH), (side * 25.0, HIGH), (side * 22.0, 20.0), (side * 1.0, 4.0)]), ahead, LAPEL);
    }
    look.torso.mark(flat(&[(-4.0, HIGH - 9.0), (4.0, HIGH - 9.0), (7.0, 12.0), (0.0, 4.0), (-7.0, 12.0)]), ahead, TIE);
    look.torso.mark(flat(&[(-7.0, HIGH), (7.0, HIGH), (4.0, HIGH - 9.0), (-4.0, HIGH - 9.0)]), ahead, paint::shade(TIE, 0.18));
    let head = &mut look.head;
    head.box_(-47.0, 8.0, HEAD_Z + 20.0, 12.0, 16.0, 14.0, 2.0, SKIN);
    head.box_(-38.0, 22.0, CHIN, 76.0, 44.0, 43.0, 5.0, SKIN);
    head.box_(38.0, 8.0, HEAD_Z + 20.0, 9.0, 16.0, 14.0, 2.0, SKIN);
    look
}

pub(crate) fn draw_face(c: &mut Canvas, face: &Eyes) {
    face.eyes(c, p3(0.0, 22.0, HEAD_Z + 34.0), 17.0, 10.5, INK, Some(0.5));
}

/// With big round glasses.
pub(crate) fn draw_teacher(c: &mut Canvas, face: &Eyes) {
    const APART: f64 = 18.5;
    const LENS: f64 = 17.0;
    const MIDDLE: f64 = HEAD_Z + 33.0;
    let frame = paint::round_pen(INK, 3.4);
    c.with_transform(face.camera.surface(22.0, false), |c| {
        for side in [-1.0, 1.0] {
            c.line(frame, Point::new(side * (APART + LENS), MIDDLE + 2.0), Point::new(side * 38.0, MIDDLE + 3.0));
            c.ellipse(Color::hex("#D8FFFFFF"), Some(frame), Point::new(side * APART, MIDDLE), LENS, LENS);
        }
    });
    face.eyes(c, p3(0.0, 22.0, MIDDLE), APART, 9.5, INK, Some(3.0));
}
