//! How they walk: on tiny legs, rocking from one foot to the other like a small creature.

use crate::iso::{p3, Camera, P3};
use crate::figure::{beside, raise, raised_side};
use crate::{paint, whiteboard};
use classroom_gfx::{Canvas, Color, Matrix};
use std::f64::consts::TAU;

/// How far two steps go at full size.
const LENGTH: f64 = 46.0;
/// On a chair the body starts at this height. On its feet it is much lower, because the legs are so short.
const SEAT: f64 = 46.0;
const HIP: f64 = 9.5;
const FOOT: f64 = 4.5;
/// How much lower somebody is on their feet than on a chair.
pub const DROP: f64 = SEAT - HIP;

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
    }
}

/// `legs`: 0 as on a chair, 1 on its feet. `wave`: how far an arm is up to wave, and where the hand swings. `body` draws the body as it sits on a chair.
/// Where the raised hand of someone who stands still is.
pub fn raised_hand(camera: Camera, up: f64) -> P3 {
    raise(p3(raised_side(camera) * 36.0, 5.0, 66.0), beside(camera, 58.0) + p3(0.0, 0.0, 118.0), up) + p3(0.0, 0.0, HIP - SEAT)
}

pub fn draw(
    c: &mut Canvas, camera: Camera, step: Step, legs: f64, colors: Colors, (up, sway): (f64, f64), writes: Option<P3>, body: &dyn Fn(&mut Canvas),
) {
    let hip = HIP + (SEAT - HIP) * (1.0 - legs);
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
        whiteboard::draw_pen(c, camera, p3(writer * 23.0, 0.0, 78.0 - DROP), goal, colors.sleeve, colors.hand);
    }
    // Seen from the front it leans to the other side than from behind. From the side one would hardly see it, so a little is left.
    let facing = camera.facing(p3(0.0, 1.0, 0.0));
    let roll = step.roll * if facing > 0.0 { -facing.max(0.6) } else { (-facing).max(0.6) };
    let middle = camera.project(p3(0.0, 0.0, SEAT));
    let tipped = Matrix::translate(-middle.x, -middle.y) * Matrix::rotate(roll) * Matrix::translate(middle.x, middle.y + SEAT - hip - step.hop);
    c.with_transform(tipped, |c| {
        // Short arms that stick out and flap along
        let mut arms = [-1.0, 1.0].map(|s| (p3(s * 23.0, 0.0, 78.0), p3(s * 36.0, 5.0, 66.0 + step.roll * s * 45.0 + step.hop * 1.5)));
        if up > 0.0 {
            let raised = &mut arms[(raised_side(camera) > 0.0) as usize].1;
            *raised = raise(*raised, beside(camera, 58.0 + sway) + p3(0.0, 0.0, 118.0), up);
        }
        arms.sort_by(|a, b| camera.depth(a.0).total_cmp(&camera.depth(b.0)));
        let arm = |c: &mut Canvas, (from, to): (P3, P3)| {
            c.line(paint::round_pen(colors.sleeve, 8.0), camera.project(from), camera.project(to));
            c.ellipse(colors.hand, None, camera.project(to), 6.0, 5.8);
        };
        if writes.is_none() {
            arm(c, arms[0]);
        }
        body(c);
        arm(c, arms[1]);
    });
}
