//! Sorts what stands on the floor from far to near. Sorting by distance is not enough: a long part can reach in front of one
//! thing and behind another. But of two areas that do not overlap, a straight line between them tells which one is nearer, and
//! seen from one direction these answers never contradict each other.

use crate::iso::{p3, Camera};
use crate::sorting::sort_by;
use classroom_gfx::Rect;

pub fn sort(floor: &[Rect], camera: Camera) -> Vec<usize> {
    let (right, front) = (camera.facing(p3(1.0, 0.0, 0.0)), camera.facing(p3(0.0, 1.0, 0.0)));
    /// What is still to come, how far away it is, and how many must be drawn before it.
    struct Left {
        index: usize,
        depth: f64,
        before: usize,
    }
    let mut left: Vec<Left> = floor
        .iter()
        .enumerate()
        .map(|(index, r)| Left {
            index,
            depth: camera.depth(p3(r.center().x, r.center().y, 0.0)),
            before: floor.iter().enumerate().filter(|(j, other)| *j != index && compare(r, other, right, front) > 0).count(),
        })
        .collect();
    sort_by(&mut left, |a, b| a.depth.total_cmp(&b.depth));
    let mut result = Vec::with_capacity(floor.len());
    while !left.is_empty() {
        // Without one that is free, somebody stands inside of something. Then the farthest goes first.
        let next = left.remove(left.iter().position(|l| l.before == 0).unwrap_or(0)).index;
        result.push(next);
        for l in &mut left {
            if compare(&floor[l.index], &floor[next], right, front) > 0 {
                l.before = l.before.saturating_sub(1);
            }
        }
    }
    result
}

/// Above zero if a is nearer to the viewer than b, zero if neither can hide the other.
fn compare(a: &Rect, b: &Rect, right: f64, front: f64) -> i32 {
    // The gap along each direction, below zero if they overlap there, and how much a is the nearer one.
    let gap_x = (a.left() - b.right()).max(b.left() - a.right());
    let gap_y = (a.top() - b.bottom()).max(b.top() - a.bottom());
    let sign = |d: f64| if d.abs() < 1e-6 { 0 } else if d > 0.0 { 1 } else { -1 };
    let x = sign(right * (a.center().x - b.center().x));
    let y = sign(front * (a.center().y - b.center().y));
    if gap_x > -0.01 && gap_y > -0.01 {
        return if x == y || y == 0 { x } else if x == 0 { y } else { 0 };
    }
    if gap_x > gap_y { x } else { y }
}
