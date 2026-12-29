//! How they walk: on tiny legs, rocking from one foot to the other like a small creature. In serious mode they walk upright instead, on legs
//! that are a little longer, and the arms swing against the legs.

use crate::iso::{p3, Camera, P3};
use crate::figure::{beside, raise, raised_side};
use crate::walk::smooth;
use crate::{paint, serious, whiteboard};
use classroom_gfx::{Canvas, Color, Matrix};
use std::f64::consts::{PI, TAU};

/// How far two steps go at full size.
const LENGTH: f64 = 46.0;
/// On a chair the body starts at this height. On its feet it is much lower, because the legs are so short.
const SEAT: f64 = 46.0;
const HIP: f64 = 9.5;
const FOOT: f64 = 4.5;
/// In serious mode: how far two steps go, how high the body is, and for how much of them each foot stands on the floor.
const CALM_LENGTH: f64 = 56.0;
const CALM_HIP: f64 = 19.0;
const STANDS: f64 = 0.56;
/// How much lower somebody is on their feet than on a chair.
pub const DROP: f64 = SEAT - HIP;

/// The same in this picture, also in serious mode.
pub fn drop() -> f64 {
    SEAT - hip(serious::level())
}

fn hip(calm: f64) -> f64 {
    HIP + (CALM_HIP - HIP) * calm
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    /// How far each foot is off the floor, left and right.
    pub lift: (f64, f64),
    /// How far each foot is in front.
    pub reach: (f64, f64),
    /// The body leans over the standing foot, in radians, to its right above zero.
    pub roll: f64,
    /// The body goes up a little with every step.
    pub hop: f64,
    /// How far each hand is in front.
    pub arms: (f64, f64),
    /// How much of it is the walk of serious mode, from 0 to 1.
    pub calm: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Colors {
    pub leg: Color,
    pub sole: Color,
    pub sleeve: Color,
    pub hand: Color,
}

/// `distance`: how far it has walked. `swing`: 0 stands still, 1 walks.
pub fn at(distance: f64, swing: f64) -> Step {
    let turn = distance / LENGTH % 1.0 * TAU;
    let (side, ahead) = turn.sin_cos();
    // While it leans to the right, the left foot is in the air and goes forward.
    Step {
        lift: (side.max(0.0) * 9.0 * swing, (-side).max(0.0) * 9.0 * swing),
        reach: (-ahead * 8.0 * swing, ahead * 8.0 * swing),
        roll: side * 0.27 * swing,
        hop: side.abs() * 4.0 * swing,
        ..Step::default()
    }
}

/// The walk of serious mode. A foot that stands stays where it is on the floor while the body goes on, and then it is carried past the other one.
fn calmly(distance: f64, swing: f64) -> Step {
    // Whoever begins to walk has both feet side by side.
    let foot = |shift: f64| {
        let part = (distance / CALM_LENGTH + STANDS / 2.0 + shift).rem_euclid(1.0);
        let far = CALM_LENGTH * STANDS / 2.0;
        if part < STANDS {
            return (0.0, far - part * CALM_LENGTH);
        }
        let k = (part - STANDS) / (1.0 - STANDS);
        ((k * PI).sin() * 5.0 * swing, (smooth(k) * 2.0 - 1.0) * far)
    };
    let (left, right) = (foot(0.0), foot(0.5));
    // Each arm goes with the leg on the other side.
    Step { lift: (left.0, right.0), reach: (left.1 * swing, right.1 * swing), arms: (right.1 * 0.75 * swing, left.1 * 0.75 * swing), calm: 1.0, ..Step::default() }
}

/// As they walk in this picture. `calm`: how much of serious mode is there.
pub fn walking(distance: f64, swing: f64, calm: f64) -> Step {
    if calm <= 0.0 {
        return at(distance, swing);
    }
    let (new, old, rest) = (calmly(distance, swing), at(distance, swing), 1.0 - calm);
    let both = |a: (f64, f64), b: (f64, f64)| (a.0 * calm + b.0 * rest, a.1 * calm + b.1 * rest);
    Step { lift: both(new.lift, old.lift), reach: both(new.reach, old.reach), roll: old.roll * rest, hop: old.hop * rest, arms: both(new.arms, old.arms), calm }
}

/// `legs`: 0 as on a chair, 1 on its feet. `wave`: how far an arm is up to wave, and where the hand swings. `body` draws the body as it sits on a chair.
/// Where the raised hand of someone who stands still is.
pub fn raised_hand(camera: Camera, up: f64) -> P3 {
    raise(p3(raised_side(camera) * 36.0, 5.0, 66.0), beside(camera, 58.0) + p3(0.0, 0.0, 118.0), up) + p3(0.0, 0.0, HIP - SEAT)
}

pub fn draw(
    c: &mut Canvas, camera: Camera, step: Step, legs: f64, colors: Colors, (up, sway): (f64, f64), writes: Option<P3>, body: &dyn Fn(&mut Canvas),
) {
    let stands = hip(step.calm);
    let hip = stands + (SEAT - stands) * (1.0 - legs);
    if legs > 0.05 {
        let mut feet = [(-11.0, step.lift.0, step.reach.0), (11.0, step.lift.1, step.reach.1)];
        let depth = |f: &(f64, f64, f64)| camera.depth(p3(f.0, f.2, 0.0));
        feet.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
        for (x, lift, reach) in feet {
            let foot = p3(x, reach * legs, FOOT + lift + (hip - FOOT) * (1.0 - legs));
            c.line(paint::round_pen(colors.leg, 11.0), camera.project(p3(x * 0.9, 0.0, hip + step.hop + 3.0)), camera.project(foot));
            c.line(paint::round_pen(colors.sole, 10.5), camera.project(foot), camera.project(foot + p3(0.0, 7.0, 0.0)));
        }
    }
    // Whoever writes on the whiteboard has one arm there: the one that is behind the body.
    let writer = if camera.facing(p3(1.0, 0.0, 0.0)) > 0.0 { -1.0 } else { 1.0 };
    if let Some(goal) = writes {
        whiteboard::draw_pen(c, camera, p3(writer * 23.0, 0.0, 78.0 - (SEAT - stands)), goal, colors.sleeve, colors.hand);
    }
    // Seen from the front it leans to the other side than from behind. From the side one would hardly see it, so a little is left.
    let facing = camera.facing(p3(0.0, 1.0, 0.0));
    let roll = step.roll * if facing > 0.0 { -facing.max(0.6) } else { (-facing).max(0.6) };
    let middle = camera.project(p3(0.0, 0.0, SEAT));
    let tipped = Matrix::translate(-middle.x, -middle.y) * Matrix::rotate(roll) * Matrix::translate(middle.x, middle.y + SEAT - hip - step.hop);
    c.with_transform(tipped, |c| {
        // Short arms that stick out and flap along
        let mut arms = [-1.0, 1.0].map(|s| (p3(s * 23.0, 0.0, 78.0), p3(s * 36.0, 5.0, 66.0 + step.roll * s * 45.0 + step.hop * 1.5)));
        if step.calm > 0.0 {
            // They hang down and swing.
            for (arm, ahead) in arms.iter_mut().zip([step.arms.0, step.arms.1]) {
                let side = arm.0.x.signum();
                arm.0.z -= 6.0 * step.calm;
                arm.1 = arm.1 + (p3(side * 35.0, 2.0 + ahead, 51.0 + ahead.abs() * 0.25) - arm.1) * step.calm;
            }
        }
        if up > 0.0 {
            let raised = &mut arms[(raised_side(camera) > 0.0) as usize].1;
            *raised = raise(*raised, beside(camera, 58.0 + sway) + p3(0.0, 0.0, 118.0), up);
        }
        let hangs = step.calm > 0.5 && up <= 0.0;
        // The body hides an arm that swings behind it.
        let depth = |arm: &(P3, P3)| camera.depth(if hangs { P3 { z: 0.0, ..arm.0 + arm.1 } } else { arm.0 });
        arms.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
        let behind = if hangs { arms.iter().filter(|a| depth(a) < 0.0).count() } else { 1 };
        let arm = |c: &mut Canvas, (from, to): (P3, P3)| {
            c.line(paint::round_pen(colors.sleeve, 8.0), camera.project(from), camera.project(to));
            c.ellipse(colors.hand, None, camera.project(to), 6.0, 5.8);
        };
        for (i, one) in arms.into_iter().enumerate() {
            if i == behind {
                body(c);
            }
            if i > 0 || writes.is_none() {
                arm(c, one);
            }
        }
        if behind > 1 {
            body(c);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_serious_mode_they_walk_upright_and_no_foot_slides() {
        const FAR: f64 = 0.25;
        for i in 0..1000 {
            let distance = i as f64 * FAR;
            let (now, next) = (walking(distance, 1.0, 1.0), walking(distance + FAR, 1.0, 1.0));
            assert!(now.roll == 0.0 && now.hop == 0.0);
            // A foot on the floor goes back as fast as the body goes on, and one of them always stands.
            let stands = |lift: (f64, f64)| lift.0 == 0.0 && lift.1 == 0.0;
            let feet = [((now.lift.0, next.lift.0), next.reach.0 - now.reach.0), ((now.lift.1, next.lift.1), next.reach.1 - now.reach.1)];
            assert!(feet.iter().all(|(lift, moved)| !stands(*lift) || (moved + FAR).abs() < 1e-6), "{distance}");
            assert!(now.lift.0 == 0.0 || now.lift.1 == 0.0);
            // Each arm goes against the leg on its side.
            assert!((now.reach.0 - now.reach.1) * (now.arms.0 - now.arms.1) <= 0.0);
            assert!((now.reach.0 - next.reach.0).abs() < 1.0 && (now.arms.0 - next.arms.0).abs() < 1.0, "no jumps");
        }
        // Without it, everything is as ever.
        let (new, old) = (walking(17.0, 1.0, 0.0), at(17.0, 1.0));
        assert!(new.reach == old.reach && new.lift == old.lift && new.roll == old.roll && new.hop == old.hop && new.calm == 0.0);
    }
}
