//! Waiting sessions send nothing until they are answered, so remember them between runs. Only the copy of the app that receives
//! reports may touch these files.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use classroom_core::{time, SessionStore, Timeline};
use serde::de::IgnoredAny;

use super::app_settings::{write_file, AppSettings};

pub fn load_sessions(store: &SessionStore, timeline: &mut Timeline) {
    // Without the first it starts anew, and without the second they return with their next report.
    if let Ok(text) = read_patiently(&AppSettings::timeline_path()) {
        timeline.load(&text, time::now());
    }
    if let Some(text) = read_sessions(&AppSettings::sessions_path()) {
        store.load(&text);
    }
}

/// What would be written anew if it could not be read: a virus scanner can have it open for a moment.
fn read_patiently(path: &Path) -> io::Result<String> {
    let mut tries = 0;
    loop {
        match fs::read(path) {
            Err(e) if e.kind() != ErrorKind::NotFound && tries < 5 => {
                tries += 1;
                sleep(Duration::from_millis(200));
            }
            result => return result.map(|bytes| String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned()),
        }
    }
}

/// Names are given for good. A power cut can cost the file, so there is a copy from the last start, as in the helper of the plugin.
pub(super) fn read_sessions(path: &Path) -> Option<String> {
    let copy = path.with_extension("json.before");
    match read_patiently(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Ok(text) if serde_json::from_str::<IgnoredAny>(&text).is_ok() => {
            let _ = write_file(&copy, &text, false);
            Some(text)
        }
        _ => fs::read_to_string(copy).ok(),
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
