//! Waiting sessions send nothing until they are answered, so remember them between runs. Only the copy of the app that receives
//! reports may touch these files.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use classroom_core::{time, SessionStore, Timeline};

use super::app_settings::{write_file, AppSettings};

pub fn load_sessions(store: &SessionStore, timeline: &mut Timeline) {
    // Without the first it starts anew, and without the second they return with their next report.
    if let Ok(bytes) = fs::read(AppSettings::timeline_path()) {
        timeline.load(&String::from_utf8_lossy(&bytes), time::now());
    }
    if let Ok(bytes) = fs::read(AppSettings::sessions_path()) {
        store.load(&String::from_utf8_lossy(&bytes));
    }
}

/// Call `save` every 3 seconds, and with `now` at the end.
pub struct Saver {
    /// A hash of what the file holds, and when it was written.
    saved: Option<(u64, Instant)>,
    timeline_at: Instant,
}

impl Saver {
    pub fn new() -> Self {
        Self { saved: None, timeline_at: Instant::now() }
    }

    pub fn save(&mut self, store: &SessionStore, timeline: &Timeline, now: bool) {
        // What cannot be written is tried again next time.
        if now || self.timeline_at.elapsed() > Duration::from_secs(60) {
            self.timeline_at = Instant::now();
            let _ = write_file(&AppSettings::timeline_path(), &timeline.save(), false);
        }
        let json = store.save();
        // It begins with the time of saving, which alone is news only now and then.
        let content = json.find(',').and_then(|at| json.get(at..)).unwrap_or(&json);
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        let content = hasher.finish();
        if matches!(self.saved, Some((saved, at)) if saved == content && at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        if write_file(&AppSettings::sessions_path(), &json, false).is_ok() {
            self.saved = Some((content, Instant::now()));
        }
    }
}
