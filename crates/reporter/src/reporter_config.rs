//! Saved next to Claude Code's settings.json, so every config folder can have its own.

use crate::files::write_file;
use classroom_core::{envelope::DEFAULT_PORT, near};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReporterConfig {
    /// Empty if only the plugin for T3 Code is installed here, and no app is connected.
    #[serde(default)]
    pub hub: String,
    #[serde(default)]
    pub key: String,
    /// The helper of the plugin gets the reports too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plugin: bool,
    /// Shown instead of the account's email address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// False keeps prompts, commands and file names on this computer.
    #[serde(default = "yes")]
    pub include_text: bool,
    /// Permission questions can be answered in the app. Only if the person asked for it on this computer.
    #[serde(default)]
    pub allow_answers: bool,
    /// Finished sessions can be started again from the app. Only if the person asked for it on this computer.
    #[serde(default)]
    pub allow_prompts: bool,
}

fn yes() -> bool {
    true
}

impl ReporterConfig {
    pub fn path_in(config_dir: &str) -> PathBuf {
        Path::new(config_dir).join("claude-classroom.json")
    }

    /// Whether it was removed. A whole folder that is missing can be on a drive that is away for a moment.
    pub fn is_removed_from(config_dir: &str) -> bool {
        Path::new(config_dir).is_dir() && !Self::path_in(config_dir).exists()
    }

    pub fn load(config_dir: &str) -> io::Result<Self> {
        let path = Self::path_in(config_dir);
        let text = std::fs::read_to_string(&path)?;
        // The message of the parser names the place only, but never what is there.
        let damaged = |line| io::Error::new(io::ErrorKind::InvalidData, format!("{} is damaged (line {line}). Run the install command from the app again.", path.display()));
        let config: Self = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| damaged(e.line()))?;
        let is_whole = if config.hub.is_empty() { config.plugin } else { !config.key.is_empty() };
        is_whole.then_some(config).ok_or_else(|| damaged(1))
    }

    pub fn save(&self, config_dir: &str) -> io::Result<()> {
        std::fs::create_dir_all(config_dir)?;
        write_file(&Self::path_in(config_dir), &serde_json::to_string_pretty(self)?, true)
    }

    /// Accepts "MY-PC", "192.168.1.5", "192.168.1.5:47800" or a full http address.
    pub fn normalize_hub(hub: &str) -> Result<String, String> {
        const WRONG: &str = "The hub address must look like MY-PC:47800.";
        let hub = hub.trim().trim_end_matches('/');
        let (scheme, rest) = hub.split_once("://").unwrap_or(("http", hub));
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(WRONG.into());
        }
        let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let place = place.rsplit('@').next().unwrap_or_default();
        let (host, port) = split_port(place).ok_or(WRONG)?;
        // Whoever wrote a port meant it, also ":80".
        Ok(match port {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None if scheme == "https" => format!("https://{host}"),
            None => format!("http://{host}:{DEFAULT_PORT}"),
        })
    }

    /// The name or the address of the app's computer, and the port. Fails for what this program cannot do.
    pub fn place_of(hub: &str) -> Result<(String, u16), String> {
        if hub.starts_with("https:") {
            return Err("https is not supported. Use http://: reports are always encrypted with the pairing key, so nothing is lost.".into());
        }
        let place = hub.strip_prefix("http://").unwrap_or(hub);
        let (host, port) = split_port(place.trim_end_matches('/')).ok_or("the address of the app is damaged. Run the install command from the app again.")?;
        let host = host.trim_start_matches('[').trim_end_matches(']').to_owned();
        if !host.contains(':') && !near::is_near_name(&host) {
            return Err(near::TOO_FAR.into());
        }
        Ok((host, port.unwrap_or(80)))
    }
}

fn split_port(place: &str) -> Option<(String, Option<u16>)> {
    // An IPv6 address has its own colons, so it stands in brackets.
    let (host, port) = match place.rfind(':') {
        Some(at) if !place.ends_with(']') => (&place[..at], Some(place[at + 1..].parse::<u16>().ok().filter(|p| *p > 0)?)),
        _ => (place, None),
    };
    let ok = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(address) => address.split('%').next()?.parse::<std::net::Ipv6Addr>().is_ok() && address.chars().all(|c| c.is_ascii_alphanumeric() || ":.%".contains(c)),
        None => host.chars().any(char::is_alphanumeric) && host.chars().all(|c| c.is_alphanumeric() || "-._".contains(c)),
    };
    ok.then(|| (host.to_lowercase(), port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn config_is_saved_to_a_new_folder_and_only_for_its_owner() {
        let temp = TempDir::new();
        let dir = temp.path("new");
        let config = ReporterConfig { hub: "http://a:1".into(), key: "k".into(), plugin: true, label: None, include_text: true, allow_answers: false, allow_prompts: false };
        config.save(&dir).unwrap();
        assert_eq!(config, ReporterConfig::load(&dir).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(0o600, std::fs::metadata(ReporterConfig::path_in(&dir)).unwrap().permissions().mode() & 0o777);
        }
    }

    #[test]
    fn reads_what_the_old_csharp_reporter_wrote() {
        let temp = TempDir::new();
        let path = ReporterConfig::path_in(&temp.path(""));
        std::fs::write(&path, "{\r\n  \"hub\": \"http://pc:47800\",\r\n  \"key\": \"ab\",\r\n  \"label\": \"M\\u00FC\",\r\n  \"includeText\": false,\r\n  \"allowAnswers\": true\r\n}").unwrap();
        let config = ReporterConfig::load(&temp.path("")).unwrap();
        assert_eq!((Some("Mü"), false, true), (config.label.as_deref(), config.include_text, config.allow_answers));
        std::fs::write(&path, "{}").unwrap();
        assert!(ReporterConfig::load(&temp.path("")).is_err());
    }

    #[test]
    fn hub_addresses() {
        for (input, expected) in [
            ("192.168.1.5", "http://192.168.1.5:47800"),
            ("my-pc:5000/", "http://my-pc:5000"),
            ("http://pc:80", "http://pc:80"),
            ("https://hub.example.com", "https://hub.example.com"),
            (" MY-PC ", "http://my-pc:47800"),
            ("HTTP://PC/some/path", "http://pc:47800"),
            ("[fe80::1]:5000", "http://[fe80::1]:5000"),
            ("[::1]", "http://[::1]:47800"),
        ] {
            assert_eq!(Ok(expected.to_owned()), ReporterConfig::normalize_hub(input));
        }
        for wrong in ["", "http:", "https:", "http://", "ftp://pc", "a b", "pc:99999", "pc:0", "pc:x", "::1", "[::1", "-", "pc\r\nx"] {
            assert!(ReporterConfig::normalize_hub(wrong).is_err(), "{wrong}");
        }
        assert_eq!(Ok(("::1".into(), 5)), ReporterConfig::place_of("http://[::1]:5"));
        assert_eq!(Ok(("pc".into(), 47800)), ReporterConfig::place_of("http://pc:47800"));
        for far in ["https://pc:47800", "http://hub.example.com:47800", "http://8.8.8.8:47800"] {
            assert!(ReporterConfig::place_of(far).is_err(), "{far}");
        }
    }
}
