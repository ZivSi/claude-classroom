//! What a table and the sofa have in common.

use crate::iso::{Camera, P3};
use classroom_core::{Session, Time};
use classroom_gfx::{Canvas, Point, Rect};
use std::sync::Arc;

/// What a picture of the room shows.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub camera: Camera,
    /// In seconds.
    pub time: f64,
    pub now: Time,
    /// What the window shows, in the screen coordinates of the place that is drawn. The rest can be left out.
    pub visible: Rect,
    /// Where the strip of the small Claude ends, in the same coordinates, and how much of it is there already, from 0 to 1.
    /// Words above it are left out: half of them says nothing.
    pub strip: Option<(f64, f64)>,
}

impl Scene {
    /// How much of a label or bubble is shown: none that is partly behind the strip.
    pub fn shows(&self, top: f64) -> f64 {
        self.strip.map_or(1.0, |(end, there)| 1.0 - there * (1.0 - below(top, end)))
    }
}

/// How much is shown of words that begin at `top`, if whatever covers them ends at `end`.
pub(crate) fn below(top: f64, end: f64) -> f64 {
    ((top - end) / 12.0 + 1.0).clamp(0.0, 1.0)
}

/// Something that stands on the floor of the room and has sessions on it: a table, or the sofa.
pub trait Place {
    /// Its middle, in its own coordinates.
    fn center(&self) -> P3;
    /// Everything it covers on the floor.
    fn footprints(&self) -> Vec<Rect>;
    /// The space it needs on screen with its labels, before scaling.
    fn bounds(&self, camera: Camera) -> Rect;
    /// The same for when it has finished growing.
    fn final_bounds(&self, camera: Camera) -> Rect;
    /// Whether something moves fast enough to need every picture.
    fn is_lively(&self, now: Time, time: f64) -> bool;
    /// Drawn before all places, so that it never falls on one.
    fn draw_shadow(&self, c: &mut Canvas, camera: Camera);
    /// Adds the floor of each part that stands on it. The room draws all parts of all places from far to near.
    fn parts(&self, out: &mut Vec<Rect>);
    /// `index`: which of `parts`.
    fn draw_part(&self, index: usize, c: &mut Canvas, scene: &Scene);
    /// Everything with text. Drawn after all places, so that nothing covers it. `ghosts_stay_for` is in milliseconds.
    fn draw_labels(&self, c: &mut Canvas, scene: &Scene, selected: Option<&str>, hovered: Option<&str>, ghosts_stay_for: Option<i64>);
    /// In the evening: what is bright, drawn over the darkness.
    fn draw_light(&self, c: &mut Canvas, scene: &Scene);
    /// The name of the place. Comes before the labels, because it must not hide who needs the person.
    fn draw_plate(&self, c: &mut Canvas, camera: Camera, now: Time);
    /// About where that name is.
    fn plate_area(&self, camera: Camera) -> Rect;
    /// Everything that must stay in sight: whoever is here, with their label, bubble and computer.
    fn taken(&self, camera: Camera, now: Time, out: &mut Vec<Rect>);
    /// The session under a point, in this place's own screen coordinates.
    /// `labels`: looks at labels and bubbles, which are drawn over everybody. Otherwise only at the figures.
    fn hit(&self, camera: Camera, point: Point, now: Time, labels: bool) -> Option<Arc<Session>>;
    /// Whose × is under a point.
    fn hit_close(&self, camera: Camera, point: Point, now: Time) -> Option<Arc<Session>>;
    /// The middle of somebody, or of whoever leads that agent. It stands still, whatever they do.
    fn middle_of(&self, camera: Camera, key: &str) -> Option<Point>;
    /// Where a bubble with the mission of a session points, or none if it is not here.
    fn mission_tip(&self, camera: Camera, key: &str, now: Time) -> Option<Point>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_not_cut_by_the_strip() {
        let scene = Scene { camera: Camera::new(0.0), time: 0.0, now: 0, visible: Rect::default(), strip: Some((100.0, 1.0)) };
        assert_eq!([0.0, 0.0, 0.5, 1.0, 1.0], [40.0, 88.0, 94.0, 100.0, 300.0].map(|top| scene.shows(top)));
        // They fade together with it.
        assert_eq!([0.75, 1.0], [40.0, 100.0].map(|top| Scene { strip: Some((100.0, 0.25)), ..scene }.shows(top)));
        assert_eq!(1.0, Scene { strip: None, ..scene }.shows(40.0));
    }
}
