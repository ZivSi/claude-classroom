//! Saved in %APPDATA%\ClaudeClassroom\settings.json.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use classroom_core::envelope;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::local_doc::decode;

/// The names in the file must stay as they are, or people would lose their pairing key.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppSettings {
    pub key: String,
    pub port: u16,
    /// A FigureTheme name. Kept as text, so that an unknown one cannot make the file unreadable.
    pub theme: String,
    /// Minutes until a ghost disappears. Zero: only when someone removes it.
    pub ghost_minutes: i64,
    /// It gets dark in the room in the evening.
    pub evenings: bool,
    pub notify_needs_you: bool,
    pub notify_finished: bool,
    /// The card of a character shows how it goes, step by step.
    pub monitoring: bool,
    /// With it, also messages that make a Claude work better.
    pub suggestions: bool,
    /// The person has heard what the sofa means for a chat.
    pub knows_sofa: bool,

    #[serde(skip)]
    problem: String,
    #[serde(skip)]
    may_not_save: bool,
    #[serde(skip)]
    folder: PathBuf,
}

impl AppSettings {
    fn folder() -> PathBuf {
        app_data().join("ClaudeClassroom")
    }

    pub fn timeline_path() -> PathBuf {
        Self::folder().join("timeline.json")
    }

    /// Which notes the person has put away.
    pub fn notes_file() -> PathBuf {
        Self::folder().join("notes.json")
    }

    pub fn sessions_path() -> PathBuf {
        Self::folder().join("sessions.json")
    }

    /// Something the person should know about this file, or empty.
    pub fn problem(&self) -> &str {
        &self.problem
    }

    pub fn load() -> Self {
        Self::load_from(Self::folder())
    }

    fn new(folder: PathBuf) -> Self {
        Self {
            key: String::new(),
            port: envelope::DEFAULT_PORT,
            theme: String::new(),
            ghost_minutes: 10,
            evenings: true,
            notify_needs_you: true,
            notify_finished: true,
            monitoring: false,
            suggestions: true,
            knows_sofa: false,
            problem: String::new(),
            may_not_save: false,
            folder,
        }
    }

    pub(super) fn load_from(folder: PathBuf) -> Self {
        let mut settings = Self::new(folder);
        let file = settings.folder.join("settings.json");
        let mut locked = false;
        for _ in 0..5 {
            match fs::read(&file) {
                Ok(bytes) => {
                    locked = false;
                    settings.parse(&decode(&bytes));
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    locked = false;
                    break;
                }
                Err(_) => {
                    // Someone else has it open.
                    locked = true;
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        if envelope::parse_key(&settings.key).is_err() {
            // A new key disconnects every computer, so never lose the old one without a word.
            if locked || file.exists() {
                settings.problem = "The settings could not be read, so there is a new pairing key: connect each computer again. The old file is settings.json.damaged.".into();
                if locked || fs::copy(&file, settings.folder.join("settings.json.damaged")).is_err() {
                    settings.may_not_save = true;
                    settings.problem = "The settings file is locked by another program. Close Claude Classroom and start it again.".into();
                }
            }
            settings.key = envelope::new_key();
            if settings.try_save().is_err() {
                settings.problem = "The pairing key could not be saved, so it changes with the next start. Is the disk full? Computers that you connect now have to be connected again.".into();
            }
        }
        settings
    }

    /// Reads each value by itself, so that one wrong value does not cost the pairing key.
    fn parse(&mut self, text: &str) {
        let Some(values) = top_level(text) else { return };
        fn get<T: DeserializeOwned>(values: &[(String, &str)], name: &str, fallback: T) -> T {
            // The last one counts if there are several.
            let value = values.iter().rev().find(|v| v.0 == name);
            value.and_then(|v| serde_json::from_str::<Option<T>>(v.1).ok().flatten()).unwrap_or(fallback)
        }
        self.key = get(&values, "Key", String::new());
        self.port = match get(&values, "Port", i32::from(envelope::DEFAULT_PORT)) {
            port @ 1..=65535 => port as u16,
            _ => envelope::DEFAULT_PORT,
        };
        self.theme = get(&values, "Theme", String::new());
        if self.theme == "Minions" {
            self.theme = "Pips".into(); // Its old name
        }
        self.ghost_minutes = i64::from(get(&values, "GhostMinutes", 10_i32).clamp(0, 100_000));
        self.evenings = get(&values, "Evenings", true);
        self.notify_needs_you = get(&values, "NotifyNeedsYou", true);
        self.notify_finished = get(&values, "NotifyFinished", true);
        self.monitoring = get(&values, "Monitoring", false);
        self.suggestions = get(&values, "Suggestions", true);
        self.knows_sofa = get(&values, "KnowsSofa", false);
    }

    pub fn save(&self) {
        let _ = self.try_save(); // If it fails, the choice holds until the app closes.
    }

    fn try_save(&self) -> io::Result<()> {
        if self.may_not_save {
            return Ok(());
        }
        write_file(&self.folder.join("settings.json"), &serde_json::to_string_pretty(self)?, true)
    }
}

/// Replaces a file in one step, so a crash cannot leave it half written. With `flush`, not even a power cut can cost the content.
/// That takes long on a slow disk, so only the pairing key gets it.
pub fn write_file(path: &Path, text: &str, flush: bool) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut draft = path.as_os_str().to_owned();
    draft.push(".tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // The pairing key, prompts and tips are nobody else's business. On Windows, the person's own folder is closed to others already.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&draft)?;
    file.write_all(text.as_bytes())?;
    if flush {
        file.sync_all()?;
    }
    drop(file);
    let mut tries = 0;
    loop {
        match fs::rename(&draft, path) {
            // On Windows, someone else can have it open for a moment. What is written without `flush` is written again soon.
            Err(_) if cfg!(windows) && flush && tries < 10 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// The names and the raw values of a JSON object, or None if it is damaged. People edit this file, so comments and a comma
/// too many are fine, and a value that makes no sense harms nothing but itself.
fn top_level(text: &str) -> Option<Vec<(String, &str)>> {
    let b = text.as_bytes();
    let mut at = skip(b, 0)?;
    if b.get(at) != Some(&b'{') {
        return None;
    }
    at = skip(b, at + 1)?;
    let mut values = Vec::new();
    while b.get(at) != Some(&b'}') {
        let end = string_end(b, at)?;
        let name = serde_json::from_str::<String>(text.get(at..end)?).unwrap_or_default();
        at = skip(b, end)?;
        if b.get(at) != Some(&b':') {
            return None;
        }
        at = skip(b, at + 1)?;
        let end = value_end(b, at)?;
        if end == at {
            return None;
        }
        values.push((name, text.get(at..end)?));
        at = skip(b, end)?;
        match b.get(at)? {
            b',' => at = skip(b, at + 1)?,
            b'}' => {}
            _ => return None,
        }
    }
    (skip(b, at + 1)? == b.len()).then_some(values)
}

/// Past spaces and comments.
fn skip(b: &[u8], mut at: usize) -> Option<usize> {
    loop {
        match b.get(at..).unwrap_or_default() {
            [b' ' | b'\t' | b'\r' | b'\n', ..] => at += 1,
            [b'/', b'/', rest @ ..] => at += 2 + rest.iter().position(|c| *c == b'\n').unwrap_or(rest.len()),
            [b'/', b'*', rest @ ..] => at += 4 + rest.windows(2).position(|c| c == b"*/")?,
            _ => return Some(at),
        }
    }
}

fn string_end(b: &[u8], start: usize) -> Option<usize> {
    if b.get(start) != Some(&b'"') {
        return None;
    }
    let mut at = start + 1;
    loop {
        match b.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
}

fn value_end(b: &[u8], mut at: usize) -> Option<usize> {
    if b.get(at) == Some(&b'"') {
        return string_end(b, at);
    }
    let mut depth = 0_usize;
    loop {
        match b.get(at)? {
            b'"' => {
                at = string_end(b, at)?;
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            b'}' | b']' | b',' | b' ' | b'\t' | b'\r' | b'\n' | b'/' if depth == 0 => return Some(at),
            b'/' => {
                let after = skip(b, at)?;
                at = after.max(at + 1);
                continue;
            }
            _ => {}
        }
        at += 1;
    }
}

/// Where Windows keeps the settings of programs. If this led to another folder, the pairing key would be lost.
#[cfg(windows)]
fn app_data() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath, KF_FLAG_CREATE};

    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: on success, `text` is a string that ends with a zero and that we have to free, which also takes null.
    let known = unsafe {
        let result = SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_CREATE as u32, std::ptr::null_mut(), &mut text);
        let known = (result >= 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, length)))
        });
        CoTaskMemFree(text.cast());
        known
    };
    known.or_else(|| std::env::var_os("APPDATA").map(PathBuf::from)).unwrap_or_default()
}

#[cfg(not(windows))]
fn app_data() -> PathBuf {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into())).join(".config"))
}
