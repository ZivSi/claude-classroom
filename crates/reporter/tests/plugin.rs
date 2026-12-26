//! `plugin install` and `plugin uninstall` as the Windows setup runs them: it goes by their exit codes.
#![cfg(unix)] // On Windows, this would change the registry of whoever runs the tests.

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let home = std::env::temp_dir().join(format!("classroom-plugin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        Home(home)
    }

    fn plugin(&self, args: &[&str]) -> i32 {
        let mut command = Command::new(env!("CARGO_BIN_EXE_claude-reporter"));
        for name in ["CLAUDE_CONFIG_DIR", "T3CODE_HOME", "XDG_CONFIG_HOME"] {
            command.env_remove(name);
        }
        command.arg("plugin").args(args).env("HOME", &self.0).output().unwrap().status.code().unwrap()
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
