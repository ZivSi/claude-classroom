//! The status of a session with a long transcript must not wait until all of it is read.
#![cfg(unix)] // The home folder comes from HOME.

use classroom_core::{envelope, SessionReport, SessionStatus};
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
fn the_status_goes_before_what_a_long_transcript_tells() {
    let home = std::env::temp_dir().join(format!("classroom-long-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let (app, key) = (TcpListener::bind("127.0.0.1:0").unwrap(), "ab".repeat(32));
    let config = serde_json::json!({"hub": format!("http://127.0.0.1:{}", app.local_addr().unwrap().port()), "key": key});
    std::fs::write(home.join(".claude/claude-classroom.json"), config.to_string()).unwrap();
    let transcript = home.join("t.jsonl");
    let used = r#"{"timestamp":"2026-01-01T10:00:00Z","message":{"id":"m","model":"model-a","usage":{"input_tokens":5,"output_tokens":7}}}"#;
    for (filling, count) in [(10, 1), (6_000_000, 2)] {
        std::fs::write(&transcript, format!("{used}\n{{\"x\":\"{}\"}}\n", "x".repeat(filling))).unwrap();
        let input = serde_json::json!({"session_id": "s", "hook_event_name": "Stop", "transcript_path": transcript});
        let mut command = Command::new(env!("CARGO_BIN_EXE_claude-reporter"));
        command.arg("hook").env("HOME", &home).env_remove("CLAUDE_CONFIG_DIR").env_remove("T3CODE_THREAD_ID");
        let mut hook = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        hook.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        let reports: Vec<SessionReport> = (0..count).map(|_| take(&app, &key)).collect();
        let output = hook.wait_with_output().unwrap();
        assert!(output.status.success() && output.stdout.is_empty());
        let (first, last) = (&reports[0], &reports[count - 1]);
        assert_eq!(Some(SessionStatus::Finished), first.status);
        assert_eq!((count == 1, Some(12)), (first.tokens.is_some(), last.tokens.map(|t| t.input + t.output)));
        assert_eq!((first.sent_at, first.rank, Some("model-a")), (last.sent_at, last.rank, last.model.as_deref()));
        assert!(count == 1 || last.status.is_none());
    }
    let _ = std::fs::remove_dir_all(&home);
}
