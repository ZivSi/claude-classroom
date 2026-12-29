//! Serious mode (`SceneView::serious`): how much of it is there in this picture. Arms go down and the walk changes softly when it is switched.

use std::cell::Cell;

/// How long it takes, in seconds.
pub(crate) const CHANGE: f64 = 0.6;

thread_local! {
    static LEVEL: Cell<f64> = const { Cell::new(0.0) };
}

/// From 0 to 1: nobody waves, and they walk like grown-ups.
pub fn level() -> f64 {
    LEVEL.get()
}

/// Before each picture.
pub fn set_level(level: f64) {
    LEVEL.set(level);
}
