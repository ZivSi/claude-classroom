//! What the hooks of a side chat tell: whom it belongs to, and its answer.
#![cfg(unix)] // The home folder comes from HOME.

use classroom_core::{envelope, SessionReport};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

/// Takes one report and says thanks.
fn take(app: &TcpListener, key: &str) -> SessionReport {
    let (mut stream, _) = app.accept().unwrap();
    let (mut request, mut part) = (Vec::new(), [0; 4096]);
    loop {
        let count = stream.read(&mut part).unwrap();
        request.extend_from_slice(&part[..count]);
        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&request[..end]).into_owned();
        let size: usize = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
        if request.len() >= end + 4 + size {
            stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
            return envelope::open_report(&request[end + 4..], &envelope::parse_key(key).unwrap()).ok().unwrap();
        }
    }
}

#[test]
fn a_side_chat_names_the_thread_that_was_asked_and_its_whole_answer() {
    let home = std::env::temp_dir().join(format!("classroom-side-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(home.join(".t3/userdata")).unwrap();
    std::fs::write(home.join(".t3/userdata/environment-id"), "env").unwrap();
    std::fs::write(home.join(".t3/userdata/statev2.sqlite"), include_bytes!("../testdata/side.sqlite")).unwrap();
    let (app, key) = (TcpListener::bind("127.0.0.1:0").unwrap(), "ab".repeat(32));
    let config = serde_json::json!({"hub": format!("http://127.0.0.1:{}", app.local_addr().unwrap().port()), "key": key});
    std::fs::write(home.join(".claude/claude-classroom.json"), config.to_string()).unwrap();
    let hook = |thread: &str, input: serde_json::Value| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_claude-reporter"));
        command.arg("hook").env("HOME", &home).env_remove("CLAUDE_CONFIG_DIR").env_remove("T3CODE_HOME").env("T3CODE_THREAD_ID", thread);
        let mut hook = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        hook.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        let report = take(&app, &key);
        let output = hook.wait_with_output().unwrap();
        assert!(output.status.success() && output.stdout.is_empty());
        report
    };
    let side = "classroom-btw-classroom-0a1b";
    let asked = hook(side, serde_json::json!({"session_id": "side", "hook_event_name": "UserPromptSubmit", "prompt": "By the way: Which port?"}));
    assert_eq!((Some("thread:1"), Some(side)), (asked.t3_parent.as_deref(), asked.t3_thread.as_deref()));
    assert_eq!(("side", None), (&*asked.session_id, asked.hidden), "a session of its own");
    // Longer than what a bubble would show.
    let answer = "It is 4242. ".repeat(50);
    let stop = |thread: &str| hook(thread, serde_json::json!({"session_id": "side", "hook_event_name": "Stop", "last_assistant_message": answer}));
    assert_eq!(Some(answer.trim()), stop(side).said.as_deref().map(str::trim));
    let parent = hook("thread:1", serde_json::json!({"session_id": "main", "hook_event_name": "UserPromptSubmit", "prompt": "Go on"}));
    assert_eq!((None, Some("Fix the login")), (parent.t3_parent.as_deref(), parent.t3_title.as_deref()));
    let _ = std::fs::remove_dir_all(&home);
}
