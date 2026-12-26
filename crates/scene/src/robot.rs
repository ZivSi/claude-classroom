//! Toy robots in three designs.

use crate::figure::{Eyes, Face, Look, Picks, INK, PALETTES, SEAT_HEIGHT};
use crate::iso::{p3, Sprite};
use crate::paint::{self, WHITE};
use classroom_gfx::{Canvas, Color};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Cube,
    Helmet,
    Tin,
}

const HEAD_Z: f64 = 84.0;
/// Kind and colours
pub(crate) const CHOICES: [u32; 2] = [3, 10];

pub(crate) fn build(picks: Picks) -> Look {
    let kind = [Kind::Cube, Kind::Helmet, Kind::Tin][picks[0] % 3];
    let (body, accent) = PALETTES[picks[1] % 10];
    let mut look = Look::new(body, accent, Face::Robot(kind));
    look.sleeve = paint::shade(body, -0.28);
    build_torso(&mut look.torso, kind, body, accent);
    build_head(&mut look.head, kind, body, accent);
    look
}

fn build_torso(torso: &mut Sprite, kind: Kind, body: Color, accent: Color) {
    let tin = kind == Kind::Tin;
    let width = if tin { 50.0 } else { 44.0 };
    torso.box_(-width / 2.0, 13.0, SEAT_HEIGHT, width, 28.0, 42.0, if tin { 5.0 } else { 13.0 }, body);
    if tin {
        torso.panel(-17.0, 13.0, 56.0, 34.0, 20.0, 3.0, paint::shade(body, -0.45));
    }
    torso.box_(-13.0, -15.0, 52.0, 26.0, 9.0, 28.0, 6.0, accent); // A little backpack
}

fn build_head(head: &mut Sprite, kind: Kind, body: Color, accent: Color) {
    // Sunk into the head: they come forward only when the head is seen from that side.
    let ears = |head: &mut Sprite, x: f64| {
        head.ball(p3(-x, 0.0, HEAD_Z + 28.0), 11.0, paint::shade(accent, -0.1)).bias(-25.0);
        head.ball(p3(x, 0.0, HEAD_Z + 28.0), 11.0, paint::shade(accent, -0.1)).bias(-25.0);
    };
    // Slits on the back of the head, so call this right after adding it.
    let vents = |head: &mut Sprite, x: f64, y: f64, z: f64, w: f64| {
        for i in 0..3 {
            head.back_panel(x, y, z + i as f64 * 8.0, w, 3.5, 1.7, paint::shade(body, -0.42));
        }
    };
    match kind {
        Kind::Cube => {
            head.box_(-37.0, 26.0, HEAD_Z, 74.0, 54.0, 64.0, 21.0, body);
            head.panel(-29.0, 26.0, HEAD_Z + 9.0, 58.0, 45.0, 15.0, INK);
            vents(head, -14.0, -28.0, HEAD_Z + 22.0, 28.0);
        }
        Kind::Helmet => {
            ears(head, 37.0);
            head.box_(-35.0, 24.0, HEAD_Z, 70.0, 50.0, 68.0, 34.0, body);
            vents(head, -13.0, -26.0, HEAD_Z + 20.0, 26.0);
            head.box_(-6.0, 14.0, HEAD_Z + 64.0, 12.0, 30.0, 15.0, 6.0, accent); // Crest
            head.box_(-29.0, 30.0, HEAD_Z + 11.0, 58.0, 7.0, 34.0, 11.0, paint::shade(body, 0.12));
            head.panel(-23.0, 30.0, HEAD_Z + 16.0, 46.0, 24.0, 7.0, INK);
        }
        Kind::Tin => {
            // Only the tip shows behind the head
            head.bar(p3(0.0, 0.0, HEAD_Z + 50.0), p3(0.0, 0.0, HEAD_Z + 70.0), 3.0, Color::hex("#4B3A55")).bias(-70.0);
            head.ball(p3(0.0, 0.0, HEAD_Z + 72.0), 6.0, accent).bias(-80.0);
            ears(head, 40.0);
            head.box_(-38.0, 24.0, HEAD_Z, 76.0, 48.0, 54.0, 10.0, body);
            for x in [-17.0, 17.0] {
                let eye = p3(x, 24.0, HEAD_Z + 29.0);
                head.spot(eye, 14.0, 14.0, INK);
                head.spot(eye, 9.5, 9.5, WHITE);
            }
            vents(head, -16.0, -24.0, HEAD_Z + 18.0, 32.0);
        }
    }
}

pub(crate) fn draw_face(c: &mut Canvas, kind: Kind, face: &Eyes) {
    match kind {
        Kind::Cube => face.eyes(c, p3(0.0, 26.0, HEAD_Z + 30.0), 11.0, 10.5, WHITE, Some(1.5)),
        Kind::Helmet => face.eyes(c, p3(0.0, 30.0, HEAD_Z + 28.0), 11.0, 10.5, Color::hex("#FFD79A"), Some(5.0)),
        Kind::Tin => face.eyes(c, p3(0.0, 24.0, HEAD_Z + 29.0), 17.0, 10.5, INK, None),
    }
}
