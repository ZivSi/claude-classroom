//! `plugin install` and `plugin uninstall` as the Windows setup runs them: it goes by their exit codes.
#![cfg(unix)] // On Windows, this would change the registry of whoever runs the tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Two installations at the same moment would find the same free port.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Its folder, and after how many seconds without a session its helper rests.
struct Home(PathBuf, &'static str);

impl Home {
    fn new(name: &str) -> Home {
        let home = std::env::temp_dir().join(format!("classroom-plugin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let home = Home(home, "600");
        home.clean_up_after_a_kill();
        home
    }

    /// Whoever ends the tests by force, as a time limit does, would leave the helper behind. This waits in a group of its own.
    fn clean_up_after_a_kill(&self) {
        let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 1; done; [ -d "$HOME" ] || exit; "$2" plugin uninstall --leave-t3; rm -rf "$HOME""#;
        let mut command = Command::new("sh");
        command.args(["-c", script, "sh", &std::process::id().to_string(), env!("CARGO_BIN_EXE_claude-reporter")]);
        let mut child = self.in_here(&mut command).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().unwrap();
        std::thread::spawn(move || child.wait());
    }

    fn in_here<'a>(&self, command: &'a mut Command) -> &'a mut Command {
        for name in ["CLAUDE_CONFIG_DIR", "T3CODE_HOME", "XDG_CONFIG_HOME"] {
            command.env_remove(name);
        }
        command.env("HOME", &self.0)
    }

    fn plugin(&self, args: &[&str]) -> i32 {
        self.run(args).0
    }

    /// The exit code, and what it says.
    fn run(&self, args: &[&str]) -> (i32, String) {
        let _turn = (args[0] == "install").then(|| ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner));
        let mut command = Command::new(env!("CARGO_BIN_EXE_claude-reporter"));
        self.in_here(&mut command).arg("plugin").args(args).env("CLASSROOM_CHECK_EVERY", "1").env("CLASSROOM_REST_AFTER", self.1);
        if self.0.to_string_lossy().contains("-moves-") {
            command.env("CLASSROOM_PORT_PATIENCE", "1");
        }
        let output = command.output().unwrap();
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
    // Only why it failed, for whoever repairs it.
    let names = |folder: &str| std::fs::read_dir(home.0.join(folder)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    assert_eq!((vec!["bin".to_owned()], vec!["failures.txt".to_owned()]), (names(".claude-classroom"), names(".claude-classroom/bin")));
    let text = std::fs::read_to_string(home.0.join(".claude-classroom/bin/failures.txt")).unwrap();
    assert!(text.contains("What: plugin install: ") && text.contains("Where: crates/reporter/src/main.rs:"), "{text}");
    home.plugin(&["uninstall", "--leave-t3"]);
    assert!(!home.has_ours());
}

#[test]
fn another_port_is_taken_when_a_program_has_ours() {
    let mut home = Home::new("port");
    home.1 = "0"; // It also hears of this while it rests.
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
fn a_helper_that_lost_its_port_takes_another_one_by_itself() {
    let home = Home::new("moves");
    assert_eq!(3, home.plugin(&["install"]), "there is no T3 Code");
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut settings = home.settings();
    settings["port"] = other.local_addr().unwrap().port().into();
    home.write(".claude-classroom/plugin/settings.json", &settings.to_string());
    let start = Instant::now();
    while home.settings()["port"] == settings["port"] || home.plugin(&["status"]) != 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "it answers nowhere");
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(settings["secret"], home.settings()["secret"]);
    assert_eq!(0, home.plugin(&["uninstall", "--leave-t3"]));
    assert!(!home.has_ours());
}

/// It waited for the helper to end, as one does after an update or when two hooks run at once, and was there when all was gone.
#[cfg(unix)]
#[test]
fn a_watcher_that_comes_too_late_does_not_bring_the_folder_back() {
    let home = Home::new("late");
    home.plugin(&["install", "--no-autostart"]);
    let bin = home.0.join(".claude-classroom/bin/claude-reporter");
    let mut late = home.in_here(Command::new(bin).args(["watch", "--after-update"])).spawn().unwrap();
    // So slow that it is surely the last one.
    let signal = |name: &str| assert!(Command::new("sh").args(["-c", &format!("kill -{name} {}", late.id())]).status().unwrap().success());
    std::thread::sleep(Duration::from_millis(300));
    signal("STOP");
    assert_eq!(0, home.plugin(&["uninstall", "--leave-t3"]));
    assert!(!home.has_ours());
    signal("CONT");
    let start = Instant::now();
    while late.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "it has nothing to do");
        std::thread::sleep(Duration::from_millis(50));
    }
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
    assert!(!events().contains("event: trouble\ndata: C"));
    home.write(".claude/settings.json", "{}");
    wait_for("lost hooks", &|| events().contains("event: trouble\ndata: Claude Code has lost the classroom"));
    assert!(home.run(&["status"]).1.contains("has lost the classroom"));
    home.plugin(&["install", "--no-autostart"]);
    assert!(has_hooks(".claude"));
    wait_for("repaired", &|| !events().contains("event: trouble\ndata: C"));
    home.write(".claude-work/settings.json", r#"{"disableAllHooks":true}"#);
    wait_for("switched off", &|| events().contains("hooks are switched off"));
}

/// For example because the name of the computer has changed: then a plain watcher runs beside the helper of before.
#[cfg(target_os = "linux")]
#[test]
fn a_plain_watcher_becomes_the_helper_when_there_is_none_any_more() {
    let home = Home::new("heir");
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let bin = home.0.join(".claude-classroom/bin/claude-reporter");
    let settings = serde_json::json!({"port": port, "secret": "a".repeat(64), "key": "b".repeat(64), "ownProgram": true, "onlyThese": true});
    home.write(".claude-classroom/plugin/settings.json", &settings.to_string());
    home.write(".claude/claude-classroom.json", r#"{"plugin":true}"#);
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_claude-reporter"), &bin).unwrap();
    // A session that is open, so that the watcher has something to do.
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
    let mut folder: String = name.trim().split('.').next().unwrap().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    folder.extend(std::fs::read_link("/proc/self/ns/pid").unwrap().to_string_lossy().chars().filter(char::is_ascii_digit));
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let started: i64 = stat.rsplit(')').next().unwrap().split_whitespace().nth(19).unwrap().parse().unwrap();
    let state = serde_json::json!({"machine": name.trim(), "sessionId": "s", "sentAt": "2026-01-01T00:00:00Z"});
    let (dir, me) = (home.0.join(".claude"), std::process::id());
    let session = serde_json::json!({"state": state, "configDir": dir, "processId": me, "processStarted": started});
    home.write(&format!(".claude-classroom/sessions/{folder}/{}.json", "A".repeat(24)), &session.to_string());

    // The one of before still runs, or so it seems.
    let lock = std::fs::File::create(home.0.join(".claude-classroom/plugin/helper.lock")).unwrap();
    lock.try_lock().unwrap();
    // Another test that starts a program right now has our copy still open for a moment.
    let start = Instant::now();
    let mut watcher = loop {
        match Command::new(&bin).arg("watch").env("HOME", &home.0).spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && start.elapsed() < Duration::from_secs(5) => std::thread::yield_now(),
            result => break result.unwrap(),
        }
    };
    std::thread::sleep(Duration::from_secs(4));
    assert!(watcher.try_wait().unwrap().is_none(), "it watches the session");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    drop(lock);
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(12), "nobody shows the page");
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = watcher.wait();
}

/// For example because the disk is full.
#[cfg(target_os = "linux")]
#[test]
fn a_hook_starts_the_helper_although_it_can_write_nothing() {
    let home = Home::new("full");
    home.plugin(&["install", "--no-autostart"]);
    let port = home.settings()["port"].as_u64().unwrap() as u16;
    let sessions = std::fs::read_dir(home.0.join(".claude-classroom/sessions")).unwrap().next().unwrap().unwrap().path();
    // A folder stands where the file of the session belongs.
    std::fs::create_dir(sessions.join("E8BC163C82EEE18733288C7D.json")).unwrap();
    // The helper is killed. An installation of another test would take its port right then.
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let bin = home.0.join(".claude-classroom/bin/claude-reporter");
    for process in std::fs::read_dir("/proc").unwrap().flatten() {
        let line = std::fs::read(process.path().join("cmdline")).unwrap_or_default();
        if line.starts_with(bin.to_str().unwrap().as_bytes()) {
            let id = process.file_name().into_string().unwrap();
            Command::new("sh").args(["-c", &format!("kill -9 {id}")]).status().unwrap();
        }
    }
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    // Hooks only trust a process with such a name.
    let claude = home.0.join("claude");
    std::fs::copy("/bin/sh", &claude).unwrap();
    let hook = r#"printf '{"session_id":"s1","hook_event_name":"UserPromptSubmit","prompt":"Hi"}' | "$0" hook; :"#;
    assert!(home.in_here(Command::new(&claude).args(["-c", hook]).arg(&bin)).status().unwrap().success());
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(5), "nobody shows the page");
        std::thread::sleep(Duration::from_millis(100));
    }
}
