//! Talks to the T3 Code server on this computer, the way its own window does: HTTP, and one WebSocket call at a time.
//! This way in is not a promise of T3 Code. So everything here may fail at any time, and nobody may depend on it.

use crate::json::Json;
use crate::{local_files, restart};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

/// The version of T3 Code's protocol that this was written for. With any other one we keep out.
const PROTOCOL: &str = "2";
const SCOPES: [&str; 3] = ["orchestration:read", "orchestration:operate", "preview:operate"];
/// How a problem begins when T3 Code has the call, but nobody knows whether it did it.
pub const NO_ANSWER: &str = "T3 Code did not answer";
/// How long an answer may take, and how large it may be.
const PATIENCE: Duration = Duration::from_secs(10);
const MAX_ANSWER: u64 = 8 << 20;

pub struct T3Api {
    port: u16,
    token: String,
}

/// Where a running server says that it runs.
fn runtime_file(home: &Path) -> PathBuf {
    home.join("userdata").join("server-runtime.json")
}

/// Changes with each start of the server. None if there was no server yet, or it ended properly.
pub fn last_start(home: &Path) -> Option<SystemTime> {
    std::fs::metadata(runtime_file(home)).and_then(|m| m.modified()).ok()
}

impl T3Api {
    /// None if T3 Code's desktop app does not run, or speaks another protocol. A server without the app is left alone: its browser
    /// tabs run in a second, hidden Chromium.
    pub fn connect(home: &Path) -> Result<Option<T3Api>, String> {
        let Some(port) = port_in(&std::fs::read_to_string(runtime_file(home)).unwrap_or_default()) else { return Ok(None) };
        let mut api = T3Api { port, token: String::new() };
        // The file outlives a crash, and then the port can belong to anybody. So first see who is there, without the token.
        let ours = std::fs::read_to_string(home.join("userdata").join("environment-id")).unwrap_or_default();
        let Ok((200, about)) = api.http("GET", "/.well-known/t3/environment", "") else { return Ok(None) };
        let about = Json::parse(&about).unwrap_or(Json::Null);
        if ours.trim().is_empty() || about.text("environmentId").as_deref() != Some(ours.trim()) {
            return Ok(None);
        }
        if about.integer("orchestrationProtocolVersion").map(|v| v.to_string()).as_deref() != Some(PROTOCOL) {
            return Err("This version of T3 Code speaks another protocol.".into());
        }
        let Ok((200, session)) = api.http("GET", "/api/auth/session", "") else { return Ok(None) };
        let session = Json::parse(&session).unwrap_or(Json::Null);
        let ways = session.get("auth").and_then(|a| a.list("bootstrapMethods")).unwrap_or_default();
        if !ways.contains(&Json::string("desktop-bootstrap")) {
            return Ok(None);
        }
        api.token = new_token(home)?;
        Ok(Some(api))
    }

    /// Status and body.
    pub fn http(&self, method: &str, path: &str, body: &str) -> Result<(u16, String), String> {
        // With HTTP 1.0 the answer simply ends where the connection does.
        let mut stream = self.open(&format!(
            "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\n{}x-t3-orchestration-protocol: {PROTOCOL}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            self.authorization(),
            body.len()
        ))?;
        let status = read_head(&mut stream)?;
        let mut text = String::new();
        stream.take(MAX_ANSWER).read_to_string(&mut text).map_err(explain)?;
        Ok((status, text))
    }

    /// Calls a method of T3 Code's WebSocket and returns its answer as JSON.
    pub fn call(&self, method: &str, payload: Json) -> Result<String, String> {
        // The key only shows that the other side speaks WebSocket. We are on the same computer, so a fixed one will do.
        let mut stream = self.open(&format!(
            "GET /ws?orchestrationProtocol={PROTOCOL} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}Upgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: Y2xhdWRlLWNsYXNzcm9vbQ==\r\n\r\n",
            self.port,
            self.authorization()
        ))?;
        let status = read_head(&mut stream)?;
        if status != 101 {
            return Err(format!("T3 Code refused the connection ({status})."));
        }
        let request = Json::Object(vec![
            ("_tag".into(), Json::string("Request")),
            ("id".into(), Json::string("1")),
            ("tag".into(), Json::string(method)),
            ("payload".into(), payload),
            ("headers".into(), Json::List(Vec::new())),
        ]);
        let no_answer = |e: io::Error| format!("{NO_ANSWER}: {method}: {e}");
        stream.get_mut().write_all(&frame(1, request.compact().as_bytes())).map_err(no_answer)?;
        let start = Instant::now();
        let mut message = Vec::new();
        while start.elapsed() < PATIENCE {
            let (kind, is_last, part) = read_frame(&mut stream).map_err(no_answer)?;
            match kind {
                0 | 1 => message.extend_from_slice(&part),
                8 => break,
                9 => stream.get_mut().write_all(&frame(10, &part)).map_err(no_answer)?,
                _ => continue,
            }
            if message.len() as u64 > MAX_ANSWER {
                break;
            }
            if kind > 1 || !is_last {
                continue;
            }
            if let Some(answer) = answer_in(&String::from_utf8_lossy(&std::mem::take(&mut message))) {
                return answer.map_err(|why| format!("{method}: {why}"));
            }
        }
        Err(format!("{NO_ANSWER}: {method}"))
    }

    fn authorization(&self) -> String {
        if self.token.is_empty() { String::new() } else { format!("Authorization: Bearer {}\r\n", self.token) }
    }

    fn open(&self, request: &str) -> Result<BufReader<TcpStream>, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let connect = || {
            let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
            stream.set_read_timeout(Some(PATIENCE))?;
            stream.set_write_timeout(Some(PATIENCE))?;
            stream.write_all(request.as_bytes())?;
            Ok(BufReader::new(stream))
        };
        connect().map_err(explain)
    }
}

/// Whether T3 Code also, or only, runs Claude Code in the Linux of Windows. That one has a home of its own, without our hooks.
pub fn uses_wsl(home: &Path) -> bool {
    let read = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(home.join("userdata").join("desktop-settings.json")).ok()?).ok();
    cfg!(any(windows, test)) && read().is_some_and(|s| s["wslOnly"] == true || s["wslBackendEnabled"] == true || (s["wslBackendEnabled"].is_null() && s["wslMode"] == "wsl"))
}

fn explain(e: io::Error) -> String {
    format!("T3 Code cannot be reached: {e}")
}

fn port_in(runtime: &str) -> Option<u16> {
    let runtime = Json::parse(runtime).ok()?;
    runtime.integer("port").and_then(|p| u16::try_from(p).ok()).filter(|p| *p != 0)
}

/// T3 Code's own command hands out a key for a few minutes. It is never saved.
fn new_token(home: &Path) -> Result<String, String> {
    let program = restart::find("t3", &[home.join("bin")]).ok_or("T3 Code's command \"t3\" was not found. Update T3 Code and open it once.")?;
    let mut command = restart::quiet(&program);
    command.args(["auth", "session", "issue", "--ttl", "5m", "--label", "Claude Classroom", "--token-only"]);
    command.args(SCOPES.iter().flat_map(|scope| ["--scope", scope])).env("T3CODE_HOME", home).current_dir(home);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("t3 could not be started: {e}"))?;
    let start = Instant::now();
    // The key is short, so it fits into the pipe before anybody reads it.
    while start.elapsed() < Duration::from_secs(30) {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Ok(Some(_)) => {
                let mut text = String::new();
                child.stdout.take().map(|out| out.take(10_000).read_to_string(&mut text));
                let token = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or_default();
                // It goes into a header.
                let is_token = token.len() > 20 && token.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
                return if is_token { Ok(token.to_owned()) } else { Err("T3 Code did not give out a key.".into()) };
            }
            Err(_) => break,
        }
    }
    restart::end_all(&mut child);
    Err("T3 Code's command \"t3\" did not answer.".into())
}

/// The status. What follows the head stays in the reader.
fn read_head(stream: &mut BufReader<TcpStream>) -> Result<u16, String> {
    let mut head = Vec::new();
    let mut limited = stream.take(64 << 10);
    loop {
        let before = head.len();
        limited.read_until(b'\n', &mut head).map_err(explain)?;
        match head.get(before..) {
            Some(b"\r\n" | b"\n") => break,
            Some([.., b'\n']) => {}
            _ => return Err("T3 Code broke off its answer.".into()),
        }
    }
    let head = String::from_utf8_lossy(&head);
    head.split_ascii_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| "T3 Code gave an answer that is not HTTP.".into())
}

/// A client has to mask what it sends. A mask of zeros is one too, and changes nothing.
fn frame(kind: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | kind];
    match content.len() {
        n @ 0..=125 => out.push(0x80 | n as u8),
        n @ 126..=0xffff => {
            out.push(0x80 | 126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(content);
    out
}

/// Its kind, whether its message ends with it, and the content.
fn read_frame(stream: &mut impl Read) -> io::Result<(u8, bool, Vec<u8>)> {
    let mut start = [0u8; 2];
    stream.read_exact(&mut start)?;
    let size = match start[1] & 0x7f {
        126 => {
            let mut size = [0u8; 2];
            stream.read_exact(&mut size)?;
            u64::from(u16::from_be_bytes(size))
        }
        127 => {
            let mut size = [0u8; 8];
            stream.read_exact(&mut size)?;
            u64::from_be_bytes(size)
        }
        n => u64::from(n),
    };
    if size > MAX_ANSWER {
        return Err(io::Error::other("the answer is too large"));
    }
    let mut content = Vec::new();
    // Not reserved in advance: the size is only a claim.
    if stream.take(size).read_to_end(&mut content)? as u64 != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok((start[0] & 0x0f, start[0] & 0x80 != 0, content))
}

/// None for a message that is not the end of our call.
fn answer_in(message: &str) -> Option<Result<String, String>> {
    let message = Json::parse(message).ok()?;
    if message.text("_tag")? == "Defect" {
        return Some(Err("T3 Code did not understand this.".into()));
    }
    let exit = message.get("exit").filter(|_| message.text("requestId").as_deref() == Some("1"))?;
    if exit.text("_tag").as_deref() == Some("Success") {
        return Some(Ok(exit.get("value").map(Json::compact).unwrap_or_default()));
    }
    let error = exit.list("cause").and_then(|c| c.first()).and_then(|c| c.get("error"));
    let why = error.and_then(|e| e.text("message").or_else(|| e.text("_tag"))).unwrap_or("T3 Code refused.".into());
    Some(Err(why.chars().filter(|c| !c.is_control()).take(200).collect()))
}

/// The home folder of T3 Code, if it was ever opened on this computer.
pub fn home() -> Option<PathBuf> {
    Some(local_files::t3_home()).filter(|home| home.join("userdata").is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_claude_runs_in_wsl() {
        let temp = crate::testing::TempDir::new();
        let home = std::path::PathBuf::from(temp.path(""));
        assert!(!uses_wsl(&home));
        std::fs::create_dir_all(home.join("userdata")).unwrap();
        for (text, expected) in [("{", false), ("{}", false), (r#"{"wslOnly":true}"#, true), (r#"{"wslBackendEnabled":false,"wslMode":"wsl"}"#, false), (r#"{"wslMode":"wsl"}"#, true)] {
            std::fs::write(home.join("userdata/desktop-settings.json"), text).unwrap();
            assert_eq!(expected, uses_wsl(&home), "{text}");
        }
    }

    #[test]
    fn frames_of_all_sizes_survive() {
        for size in [0, 1, 125, 126, 0xffff, 0x10000] {
            let content = vec![7u8; size];
            let sent = frame(1, &content);
            // The same without the mask is what a server sends.
            let head = sent.len() - size - 4;
            let mut answer = sent[..head].to_vec();
            answer[1] &= 0x7f;
            answer.extend_from_slice(&content);
            assert_eq!((1, true, content), read_frame(&mut answer.as_slice()).unwrap());
        }
    }

    #[test]
    fn broken_and_huge_frames_are_refused() {
        for bad in [&[][..], &[0x81], &[0x81, 5, 1], &[0x81, 126, 1], &[0x81, 127, 255, 255, 255, 255, 255, 255, 255, 255]] {
            assert!(read_frame(&mut &bad[..]).is_err());
        }
    }

    #[test]
    fn only_the_end_of_our_call_is_an_answer() {
        assert_eq!(None, answer_in(r#"{"_tag":"Pong"}"#));
        assert_eq!(None, answer_in(r#"{"_tag":"Exit","requestId":"2","exit":{"_tag":"Success","value":1}}"#));
        assert_eq!(None, answer_in("nonsense"));
        assert_eq!(Some(Ok(r#"{"a":1}"#.into())), answer_in(r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Success","value":{"a":1}}}"#));
        assert_eq!(Some(Ok(String::new())), answer_in(r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Success"}}"#));
        let failed = r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"message":"Thread x\nexists."}}]}}"#;
        assert_eq!(Some(Err("Thread xexists.".into())), answer_in(failed));
        assert!(answer_in(r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":[]}}"#).unwrap().is_err());
    }

    #[test]
    fn the_port_is_read_carefully() {
        assert_eq!(Some(3773), port_in(r#"{"port":3773}"#));
        for bad in ["", "{}", r#"{"port":0}"#, r#"{"port":70000}"#, r#"{"port":"1"}"#] {
            assert_eq!(None, port_in(bad));
        }
    }
}
