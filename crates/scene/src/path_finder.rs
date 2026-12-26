//! Finds a way over the floor around the furniture.

use crate::iso::{p3, P3};
use classroom_gfx::{Point, Rect};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const ELBOW: f64 = 18.0;

/// The cheapest comes out of the heap first, and of equal ones the one with the lower number.
struct Open(f64, u32);
impl PartialEq for Open {
    fn eq(&self, other: &Open) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Open) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    fn cmp(&self, other: &Open) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

pub fn find(from: P3, to: P3, furniture: &[Rect]) -> Vec<P3> {
    let blocked: Vec<Rect> = furniture.iter().map(|r| r.inflate(ELBOW)).collect();
    let ends = Rect::from_points(Point::new(from.x, from.y), Point::new(to.x, to.y));
    let room = blocked.iter().fold(ends, |a, b| a.union(*b)).inflate(80.0);
    // Larger steps in a very large room.
    let cell = 24f64.max((room.w * room.h / 400_000.0).sqrt());
    if !cell.is_finite() {
        return vec![from, to];
    }
    let (columns, rows) = ((room.w / cell) as usize + 1, (room.h / cell) as usize + 1);
    let middle = |i: usize| Point::new(room.x + ((i % columns) as f64 + 0.5) * cell, room.y + ((i / columns) as f64 + 0.5) * cell);
    let mut free = vec![true; columns * rows];
    for r in &blocked {
        for y in (((r.y - room.y) / cell) as usize).saturating_sub(1)..rows {
            if room.y + (y as f64 + 0.5) * cell > r.bottom() {
                break;
            }
            for x in (((r.x - room.x) / cell) as usize).saturating_sub(1)..columns {
                if room.x + (x as f64 + 0.5) * cell > r.right() {
                    break;
                }
                if r.contains(middle(y * columns + x)) {
                    free[y * columns + x] = false;
                }
            }
        }
    }
    let nearest = |p: P3| {
        let p = Point::new(p.x, p.y);
        let mut best = None;
        let mut least = f64::MAX;
        for (i, _) in free.iter().enumerate().filter(|f| *f.1) {
            let d = middle(i).distance(p);
            if d < least {
                (best, least) = (Some(i), d);
            }
        }
        best
    };
    let (Some(start), Some(goal)) = (nearest(from), nearest(to)) else { return vec![from, to] };
    const NOWHERE: u32 = u32::MAX;
    let mut cost = vec![f64::MAX; free.len()];
    let mut before = vec![NOWHERE; free.len()];
    let mut open = BinaryHeap::new();
    cost[start] = 0.0;
    open.push(Open(0.0, start as u32));
    let end = middle(goal);
    while let Some(Open(_, here)) = open.pop() {
        let at = here as usize;
        if at == goal {
            break;
        }
        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                let (x, y) = ((at % columns) as i64 + dx, (at / columns) as i64 + dy);
                if (dx, dy) == (0, 0) || x < 0 || y < 0 || x >= columns as i64 || y >= rows as i64 {
                    continue;
                }
                let next = y as usize * columns + x as usize;
                if !free[next] {
                    continue;
                }
                let sum = cost[at] + ((dx * dx + dy * dy) as f64).sqrt();
                if sum >= cost[next] {
                    continue;
                }
                (cost[next], before[next]) = (sum, here);
                open.push(Open(sum + middle(next).distance(end) / cell, next as u32));
            }
        }
    }
    if cost[goal] == f64::MAX {
        return vec![from, to];
    }

    let mut way = vec![end];
    let mut i = before[goal];
    while i != NOWHERE {
        way.push(middle(i as usize));
        i = before[i as usize];
    }
    way.reverse();
    // Straight on for as long as nothing is in between, instead of along the grid.
    let mut path = vec![from];
    let mut i = 0;
    while i < way.len() {
        path.push(p3(way[i].x, way[i].y, 0.0));
        i = (i + 1..way.len()).rev().find(|j| is_clear(way[i], way[*j], &blocked)).unwrap_or(i + 1);
    }
    path.push(to);
    path
}

fn is_clear(a: Point, b: Point, blocked: &[Rect]) -> bool {
    let way = b - a;
    !blocked.iter().any(|r| {
        // The stretch of the way that is inside, first between its left and right side, then between the other two.
        let (mut enter, mut leave) = (0f64, 1f64);
        for (from, step, low, high) in [(a.x, way.x, r.left(), r.right()), (a.y, way.y, r.top(), r.bottom())] {
            if step.abs() < 1e-9 {
                if from < low || from > high {
                    leave = -1.0;
                }
                continue;
            }
            let (one, two) = ((low - from) / step, (high - from) / step);
            (enter, leave) = (enter.max(one.min(two)), leave.min(one.max(two)));
        }
        enter < leave
    })
}
