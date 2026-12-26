//! Ninjas in dark suits, with a headband in their own colour and a sword on the back.

use crate::figure::{Eyes, Face, Look, Picks, INK, SEAT_HEIGHT};
use crate::iso::p3;
use crate::paint;
use classroom_gfx::{Canvas, Color};

const HEAD: f64 = 86.0;
/// Suit, headband and skin
pub(crate) const CHOICES: [u32; 3] = [7, 6, 4];

pub(crate) fn build(picks: Picks) -> Look {
    const SUIT: [Color; 7] =
        [Color::hex("#2E2A44"), Color::hex("#23406B"), Color::hex("#5A1F3B"), Color::hex("#1F4D46"), Color::hex("#4A2A72"), Color::hex("#3A3A42"), Color::hex("#7A2430")];
    const BAND: [Color; 6] =
        [Color::hex("#E8303A"), Color::hex("#F7C83E"), Color::hex("#3FC1C9"), Color::hex("#F583B4"), Color::hex("#8BD450"), Color::hex("#FF8A3C")];
    const SKIN: [Color; 4] = [Color::hex("#FBD3B4"), Color::hex("#EDB58A"), Color::hex("#C98A5E"), Color::hex("#7E5038")];
    let (body, accent, skin) = (SUIT[picks[0] % 7], BAND[picks[1] % 6], SKIN[picks[2] % 4]);
    let mut look = Look::new(body, accent, Face::Ninja);
    (look.sleeve, look.hand) = (paint::shade(body, 0.12), skin);

    let torso = &mut look.torso;
    torso.box_(-21.0, 12.0, SEAT_HEIGHT, 42.0, 25.0, 42.0, 12.0, body);
    // Sash, front and back
    torso.box_(-21.0, 13.0, SEAT_HEIGHT + 8.0, 42.0, 2.0, 8.0, 2.0, accent);
    torso.box_(-21.0, -12.0, SEAT_HEIGHT + 8.0, 42.0, 2.0, 8.0, 2.0, accent);
    torso.bar(p3(-26.0, -18.0, SEAT_HEIGHT + 6.0), p3(28.0, -18.0, 98.0), 6.0, INK); // Sword
    torso.bar(p3(28.0, -18.0, 98.0), p3(42.0, -18.0, 112.0), 7.0, accent);

    let head = &mut look.head;
    head.box_(-30.0, 24.0, HEAD, 60.0, 46.0, 56.0, 25.0, body);
    head.panel(-23.0, 24.0, HEAD + 18.0, 46.0, 18.0, 9.0, skin);
    // Headband, with loose ends at the back
    head.box_(-29.0, 25.0, HEAD + 36.0, 58.0, 3.0, 8.0, 2.0, accent);
    head.box_(-29.0, -20.0, HEAD + 36.0, 58.0, 3.0, 8.0, 2.0, accent);
    head.bar(p3(4.0, -26.0, HEAD + 40.0), p3(20.0, -30.0, HEAD + 22.0), 6.0, paint::shade(accent, -0.12));
    head.bar(p3(4.0, -26.0, HEAD + 40.0), p3(27.0, -30.0, HEAD + 34.0), 6.0, accent);
    look
}

pub(crate) fn draw_face(c: &mut Canvas, face: &Eyes) {
    face.eyes(c, p3(0.0, 24.0, HEAD + 26.0), 11.0, 9.5, INK, None);
}
