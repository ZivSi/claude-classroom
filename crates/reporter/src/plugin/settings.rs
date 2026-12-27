//! What the helper and its hooks have to know, in ~/.claude-classroom/plugin. Only its owner can read it.

use crate::files::write_file;
use classroom_core::envelope;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 48291;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub port: u16,
    /// Opens the page. It is in the page's address, so it never does anything else.
    pub secret: String,
    /// Seals the reports of the hooks.
    pub key: String,
    /// The Claude Code config folders whose hooks report to the helper.
    #[serde(default)]
    pub folders: Vec<String>,
    /// This installation brought the program that the hooks run, so it takes it away again.
    #[serde(default)]
    pub own_program: bool,
    /// The person chose the folder, so others are not looked for.
    #[serde(default)]
    pub only_these: bool,
}

pub fn folder(state_dir: &Path) -> PathBuf {
    state_dir.join("plugin")
}

impl Settings {
    pub fn new(port: u16) -> Settings {
        Settings { port, secret: envelope::new_key(), key: envelope::new_key(), folders: Vec::new(), own_program: false, only_these: false }
    }

    fn path(state_dir: &Path) -> PathBuf {
        folder(state_dir).join("settings.json")
    }

    /// Whether there is an installation, even a damaged one.
    pub fn exist(state_dir: &Path) -> bool {
        Self::path(state_dir).exists()
    }

    /// None if the plugin is not installed, or if the file is damaged.
    pub fn load(state_dir: &Path) -> Option<Settings> {
        let settings: Settings = serde_json::from_slice(&std::fs::read(Self::path(state_dir)).ok()?).ok()?;
        let is_secret = |text: &str| text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        (settings.port != 0 && is_secret(&settings.secret) && is_secret(&settings.key)).then_some(settings)
    }

    pub fn save(&self, state_dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(folder(state_dir))?;
        // Whoever knows the secret sees every session. On Windows, the person's own folder is closed to others already.
        #[cfg(unix)]
        std::fs::set_permissions(folder(state_dir), std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        write_file(&Self::path(state_dir), &serde_json::to_string_pretty(self)?, true)
    }

    pub fn remove(state_dir: &Path) -> io::Result<()> {
        match std::fs::remove_file(Self::path(state_dir)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// The page, with the secret that opens it.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?k={}", self.port, self.secret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn only_whole_settings_count() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        assert!(!Settings::exist(&dir) && Settings::load(&dir).is_none());
        let settings = Settings::new(5);
        settings.save(&dir).unwrap();
        assert_eq!(Some(&settings), Settings::load(&dir).as_ref());
        assert_ne!(settings.secret, settings.key);
        for wrong in [Settings { port: 0, ..settings.clone() }, Settings { secret: String::new(), ..settings.clone() }, Settings { key: "é".repeat(32), ..settings }] {
            wrong.save(&dir).unwrap();
            assert!(Settings::load(&dir).is_none() && Settings::exist(&dir));
        }
        std::fs::write(Settings::path(&dir), [0xff, 0xfe]).unwrap();
        assert!(Settings::load(&dir).is_none());
        Settings::remove(&dir).unwrap();
        Settings::remove(&dir).unwrap();
        assert!(!Settings::exist(&dir));
    }
}
