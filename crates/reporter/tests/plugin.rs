//! `plugin install` and `plugin uninstall` as the Windows setup runs them: it goes by their exit codes.
#![cfg(unix)] // On Windows, this would change the registry of whoever runs the tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Two installations at the same moment would find the same free port.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let home = std::env::temp_dir().join(format!("classroom-plugin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        Home(home)
    }

    fn plugin(&self, args: &[&str]) -> i32 {
        self.run(args).0
    }

    /// The exit code, and what it says.
    fn run(&self, args: &[&str]) -> (i32, String) {
        let _turn = (args[0] == "install").then(|| ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner));
        let mut command = Command::new(env!("CARGO_BIN_EXE_claude-reporter"));
        for name in ["CLAUDE_CONFIG_DIR", "T3CODE_HOME", "XDG_CONFIG_HOME"] {
            command.env_remove(name);
        }
        let output = command.arg("plugin").args(args).env("HOME", &self.0).env("CLASSROOM_CHECK_EVERY", "1").output().unwrap();
        (output.status.code().unwrap(), String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn settings(&self) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(self.0.join(".claude-classroom/plugin/settings.json")).unwrap()).unwrap()
    }

    fn has_ours(&self) -> bool {
        self.0.join(".claude-classroom").exists()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        self.plugin(&["uninstall", "--leave-t3"]); // Ends the helper, also after a failure.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_failed_installation_leaves_nothing() {
    let home = Home::new("failed");
    home.write(".claude/settings.json", "{ damaged");
    assert_eq!(1, home.plugin(&["install"]));
    assert!(!home.has_ours());
}

#[test]
fn another_port_is_taken_when_a_program_has_ours() {
    let home = Home::new("port");
    assert_eq!(3, home.plugin(&["install"]), "there is no T3 Code");
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut settings = home.settings();
    settings["port"] = other.local_addr().unwrap().port().into();
    home.write(".claude-classroom/plugin/settings.json", &settings.to_string());
    std::thread::sleep(std::time::Duration::from_secs(6)); // The helper has seen that, and has no port now.
    assert_eq!(3, home.plugin(&["install"]));
    assert_ne!(settings["port"], home.settings()["port"]);
    assert_eq!(settings["secret"], home.settings()["secret"]);
    assert_eq!(0, home.plugin(&["status"]), "it answers there");
    assert_eq!(0, home.plugin(&["uninstall"]));
    assert!(!home.has_ours());
}

#[test]
fn it_can_be_removed_after_t3_code() {
    let home = Home::new("gone");
    home.write(".t3/userdata/settings.json", "{}");
    assert_eq!(0, home.plugin(&["install"]));
    home.write(".claude/settings.json", "{ damaged");
    assert_eq!(1, home.plugin(&["uninstall"]), "the hooks have to go first");
    home.write(".claude/settings.json", "{}");
    // As if T3 Code had run meanwhile.
    home.write(".claude-classroom/t3-room.json", r#"{"id":"classroom-1","is_begun":true,"is_made":true}"#);
    home.write(".claude-classroom/t3/classroom-1/favicon.svg", "");
    assert_eq!(3, home.plugin(&["uninstall"]));
    assert!(home.has_ours(), "so that this can be done again");
    assert_eq!(0, home.plugin(&["uninstall", "--leave-t3"]));
    assert!(!home.has_ours());
}

#[test]
fn new_accounts_join_by_themselves_and_lost_hooks_are_told() {
    let home = Home::new("later");
    home.plugin(&["install", "--no-autostart"]);
    let wait_for = |what: &str, is_there: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !is_there() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    // T3 Code gets a second account, and Claude Code makes its folder a little later.
    let work = home.0.join(".claude-work");
    let account = serde_json::json!({"providerInstances": {"work": {"driver": "claudeAgent", "config": {"homePath": work}}}});
    home.write(".t3/userdata/settings.json", &account.to_string());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!work.exists());
    home.write(".claude-work/settings.json", r#"{"mine":1}"#);
    let has_hooks = |folder: &str| std::fs::read_to_string(home.0.join(folder).join("settings.json")).is_ok_and(|t| t.contains("claude-reporter"));
    wait_for("the new account", &|| has_hooks(".claude-work") && home.settings()["folders"].as_array().unwrap().len() == 2);
    assert!(std::fs::read_to_string(work.join("settings.json")).unwrap().contains("mine"));

    // The hooks get lost. The page says so, and an installation repairs it.
    let settings = home.settings();
    let events = || {
        let mut stream = TcpStream::connect(("127.0.0.1", settings["port"].as_u64().unwrap() as u16)).unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(700))).unwrap();
        write!(stream, "GET /events?k={} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", settings["secret"].as_str().unwrap(), settings["port"]).unwrap();
        let (mut text, mut part) = (String::new(), [0; 4096]);
        while let Ok(count @ 1..) = stream.read(&mut part) {
            text += &String::from_utf8_lossy(&part[..count]);
        }
        text
    };
    assert!(!events().contains("event: trouble"));
    home.write(".claude/settings.json", "{}");
    wait_for("lost hooks", &|| events().contains("event: trouble\ndata: Claude Code has lost the classroom"));
    assert!(home.run(&["status"]).1.contains("has lost the classroom"));
    home.plugin(&["install", "--no-autostart"]);
    assert!(has_hooks(".claude"));
    wait_for("repaired", &|| !events().contains("event: trouble"));
    home.write(".claude-work/settings.json", r#"{"disableAllHooks":true}"#);
    wait_for("switched off", &|| events().contains("hooks are switched off"));
}
