//! How the mascot of Claude Code works: it pulls its laptop up with one arm, slams it on the table, throws both arms up,
//! and then bends low over the keys and hammers at them with one arm after the other.

use std::f64::consts::{PI, TAU};

/// Seconds from one slam to the next. In between it types, with a short rest now and then.
pub(crate) const ROUND: f64 = 240.0;
/// Seconds from one rest to the next.
const REST: f64 = 9.0;
/// Strokes per second of each hand.
const STROKES: f64 = 5.0;

// The steps of a round, in seconds
const GRAB: f64 = 0.42;
const HIGH: f64 = 0.66;
const SLAM: f64 = 0.84;
const DOWN: f64 = 0.94;
const FISTS: f64 = 1.02;
const LUNGE: f64 = 1.32;
const TYPE: f64 = 1.44;
/// After a whole number of strokes.
const STOP: f64 = 239.64;

#[derive(Clone, Copy, Default)]
pub(crate) struct Typing {
    /// Height of the left and the right hand above the keys while they type.
    pub hands: [f64; 2],
    /// 0: the computer stands on the table, 1: it is held up beside the head.
    pub lift: f64,
    /// 0: hands at the keys, 1: both beside the head.
    pub fists: f64,
    /// How far the computer jumps above the table.
    pub jump: f64,
    /// 0: upright, 1: bent low over the keys.
    pub bend: f64,
    /// One eye is closed while it reaches for the computer.
    pub winks: bool,
}

/// `t`: the time with the phase of the figure, so that hands, head and computer go together.
pub(crate) fn at(t: f64) -> Typing {
    let now = t.rem_euclid(ROUND);
    let part = |from: f64, to: f64| ((now - from) / (to - from)).clamp(0.0, 1.0);
    let mut typing = Typing {
        lift: smooth(part(GRAB, HIGH)) * (1.0 - part(SLAM, DOWN).powi(2)),
        fists: smooth(part(FISTS, FISTS + 0.2)) * (1.0 - part(LUNGE, TYPE).powi(2)),
        jump: (part(DOWN, DOWN + 0.2) * PI).sin() * 6.0,
        bend: if now < SLAM { smooth(part(0.0, 0.2)) * 0.6 * (1.0 - part(GRAB, HIGH)) } else { part(LUNGE, TYPE) * (1.0 - smooth(part(STOP, ROUND))) },
        winks: now < GRAB,
        ..Typing::default()
    };
    if (TYPE..STOP).contains(&now) {
        // At rest it lifts its head a little and its hands lie still.
        let rest = (((now - TYPE) / (STOP - TYPE) * ((STOP - TYPE) / REST).floor()).fract() * REST - REST + 1.2).max(0.0);
        let busy = 1.0 - smooth((rest / 0.3).min(1.0)) * (1.0 - smooth(((rest - 0.9) / 0.3).clamp(0.0, 1.0)));
        typing.bend *= 0.55 + 0.45 * busy;
        let beat = (now - TYPE) * STROKES * TAU;
        typing.hands = [beat.sin(), -beat.sin()].map(|s| s.max(0.0) * 9.0 * busy);
        typing.jump = beat.sin().abs() * 0.9 * busy;
    }
    typing
}

impl Typing {
    /// Without the slam, for those who share a computer or have a hand elsewhere.
    pub fn calm(self) -> Typing {
        Typing { lift: 0.0, fists: 0.0, winks: false, ..self }
    }
}

fn smooth(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_leaps_from_one_moment_to_the_next() {
        let step = 0.002;
        for i in 0..(2.0 * ROUND / step) as usize {
            let (a, b) = (at(i as f64 * step), at((i + 1) as f64 * step));
            assert!((a.lift - b.lift).abs() < 0.06 && (a.fists - b.fists).abs() < 0.06 && (a.bend - b.bend).abs() < 0.03, "{i}");
            assert!((a.jump - b.jump).abs() < 0.4 && (0..2).all(|h| (a.hands[h] - b.hands[h]).abs() < 1.0), "{i}");
            assert!(b.lift == 0.0 || b.fists == 0.0, "the computer is down before both arms go up");
        }
    }
}
