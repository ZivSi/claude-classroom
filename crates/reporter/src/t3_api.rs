//! Talks to the T3 Code server on this computer, the way its own window does: HTTP, and one WebSocket call at a time. Also to one on another
//! computer in the same network, for which the person has made a pairing code (`plugin/remote.rs`).
//! This way in is not a promise of T3 Code. So everything here may fail at any time, and nobody may depend on it.

mod old;
pub use old::NO_SIDE_CHATS;

use crate::gunzip::gunzip;
use crate::json::Json;
use crate::process::{self, ProcessId};
use crate::{local_files, restart};
use classroom_core::{near, time, Time};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// The version of T3 Code's protocol that this was written for: from 0.1.0 on.
const PROTOCOL: &str = "2";
/// The one up to 0.0.45 (`t3_api/old.rs`). With any other one we keep out.
const OLD_PROTOCOL: &str = "1";
const SCOPES: [&str; 3] = ["orchestration:read", "orchestration:operate", "preview:operate"];
/// How a problem begins when T3 Code has the call, but nobody knows whether it did it.
pub const NO_ANSWER: &str = "T3 Code did not answer";
/// How a problem begins when nobody is there, or the answer broke off.
pub const NOT_REACHED: &str = "T3 Code cannot be reached";
/// How a problem ends when this T3 Code does not know the method.
pub const NOT_KNOWN: &str = "T3 Code did not understand this.";
/// How long an answer may take, and how large it may be.
const PATIENCE: Duration = Duration::from_secs(10);
/// A virus scanner can look through the whole program first, which has 160 MB. Whoever is ended too early never gets a key.
const KEY_PATIENCE: Duration = Duration::from_secs(90);
/// So long for the first answer. Up to 0.1.0, T3 Code never answers a question that comes a moment before it is ready, but it does answer the next one.
/// Longer than it takes to find out that nobody is there: on Windows, two seconds.
const FIRST: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 2500 });
/// The same for a list or a chat of another computer: so long without a single byte, and so long in all, because the line can be weak.
const SILENCE: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });
const WHOLE: Duration = Duration::from_millis(if cfg!(test) { 1500 } else { 30_000 });
/// Who has news for us says that it is still there within this time.
const SIGN_OF_LIFE: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 4000 });
const MAX_ANSWER: u64 = 8 << 20;
const JSON: &str = "application/json";
pub const OTHER_VERSION: &str = "This version of T3 Code speaks another protocol.";

#[derive(Clone)]
pub struct T3Api {
    address: SocketAddr,
    token: String,
    /// So long nobody may be silent, and so long an answer may take.
    patience: (Duration, Duration),
    /// The person has said that this address is in their own network, although it does not look like that.
    is_confirmed: bool,
    /// It speaks the old protocol.
    is_old: bool,
}

/// What came back.
#[derive(Debug, Default)]
pub struct Answer {
    pub status: u16,
    pub text: String,
    /// So far that computer's clock is behind ours. None: it did not say.
    pub clock: Option<i64>,
    /// The mark of this answer. Whoever shows it gets the same answer only once.
    pub mark: String,
}

/// Who answers at an address.
pub struct About {
    pub environment: String,
    pub label: String,
    /// So far that computer's clock is behind ours.
    pub clock: i64,
    /// It speaks the old protocol.
    pub is_old: bool,
}

/// Where a running server says that it runs.
fn runtime_file(home: &Path) -> PathBuf {
    home.join("userdata").join("server-runtime.json")
}

/// Changes with each start of the server. None if there was no server yet, or it ended properly.
pub fn last_start(home: &Path) -> Option<SystemTime> {
    std::fs::metadata(runtime_file(home)).and_then(|m| m.modified()).ok()
}

/// The app that has started this server. It can start another one while its window stays, for example after a crash.
pub fn app(home: &Path) -> Option<ProcessId> {
    let text = std::fs::read_to_string(runtime_file(home)).ok()?;
    let about = Json::parse(&text).ok()?;
    process::parent_of(i32::try_from(about.integer("pid")?).ok()?)
}

/// Whether the server that said that it runs is still there. Its number can belong to something else by now, so its program has to be T3 Code's.
pub fn is_alive(home: &Path) -> bool {
    let text = std::fs::read_to_string(runtime_file(home)).unwrap_or_default();
    let server = Json::parse(&text).ok().and_then(|about| i32::try_from(about.integer("pid")?).ok());
    let program = server.and_then(process::image_of);
    program.and_then(|p| Some(p.file_name()?.to_string_lossy().to_lowercase())).is_some_and(|name| name.starts_with("t3"))
}

impl T3Api {
    /// None if T3 Code's desktop app does not run. A server without the app is left alone: its browser tabs run in a second, hidden Chromium.
    pub fn connect(home: &Path) -> Result<Option<T3Api>, String> {
        let Some(port) = port_in(&std::fs::read_to_string(runtime_file(home)).unwrap_or_default()) else { return Ok(None) };
        let mut api = T3Api { patience: (PATIENCE, WHOLE), ..T3Api::at((Ipv4Addr::LOCALHOST, port).into(), "") };
        // The file outlives a crash, and then the port can belong to anybody. So first see who is there, without the token.
        let ours = std::fs::read_to_string(home.join("userdata").join("environment-id")).unwrap_or_default();
        let Ok((200, about)) = api.first("/.well-known/t3/environment") else { return Ok(None) };
        let about = Json::parse(&about).unwrap_or(Json::Null);
        if ours.trim().is_empty() || about.text("environmentId").as_deref() != Some(ours.trim()) {
            return Ok(None);
        }
        api.is_old = is_old(&about).ok_or(OTHER_VERSION)?;
        let Ok((200, session)) = api.http("GET", "/api/auth/session", "") else { return Ok(None) };
        let session = Json::parse(&session).unwrap_or(Json::Null);
        let ways = session.get("auth").and_then(|a| a.list("bootstrapMethods")).unwrap_or_default();
        if !ways.contains(&Json::string("desktop-bootstrap")) {
            return Ok(None);
        }
        api.token = new_token(restart::t3_commands(home), api.is_old, |token| api.accepts(token))?;
        Ok(Some(api))
    }

    /// Whether this server takes the key.
    fn accepts(&self, token: &str) -> bool {
        let session = T3Api { token: token.into(), patience: self.patience, ..T3Api::at(self.address, "") }.http("GET", "/api/auth/session", "");
        session.is_ok_and(|(_, answer)| Json::parse(&answer).is_ok_and(|answer| answer.get("authenticated") == Some(&Json::Bool(true))))
    }

    /// The T3 Code of another computer. Empty token: for `about` and `exchange`.
    pub fn at(address: SocketAddr, token: &str) -> T3Api {
        T3Api { address, token: token.into(), patience: (SILENCE, WHOLE), is_confirmed: false, is_old: false }
    }

    /// `is_old`: what `about` has said.
    pub fn speaking(self, is_old: bool) -> T3Api {
        T3Api { is_old, ..self }
    }

    /// `is_confirmed`: only what the person has answered for exactly this computer.
    pub fn confirmed(self, is_confirmed: bool) -> T3Api {
        T3Api { is_confirmed, ..self }
    }

    /// Who is there. Asked before anybody gets a key: an address can belong to somebody else tomorrow.
    pub fn about(&self) -> Result<About, String> {
        // Whoever drips is no T3 Code, and others can be tried meanwhile.
        let nobody = T3Api { patience: (SILENCE, SILENCE), is_confirmed: self.is_confirmed, ..T3Api::at(self.address, "") };
        let Answer { status, text, clock, .. } = nobody.send("GET", "/.well-known/t3/environment", JSON, "", "")?;
        let about = Json::parse(&text).unwrap_or(Json::Null);
        let environment = about.text("environmentId").filter(|id| status == 200 && !id.is_empty()).ok_or("This is not T3 Code.")?;
        let is_old = is_old(&about).ok_or(OTHER_VERSION)?;
        let label = classroom_core::text::clean(&about.text("label").unwrap_or_default(), 60);
        Ok(About { environment: environment.into_owned(), label, clock: clock.unwrap_or(0), is_old })
    }

    /// Turns a pairing code into a key that can only read chats and write into them, and says for how many seconds it holds.
    /// None: the code is wrong, used or too old.
    pub fn exchange(&self, code: &str) -> Result<Option<(String, i64)>, String> {
        let urn = "urn%3Aietf%3Aparams%3Aoauth%3A";
        let body = format!(
            "grant_type={urn}grant-type%3Atoken-exchange&subject_token={code}&subject_token_type=urn%3At3%3Aparams%3Aoauth%3Atoken-type%3Aenvironment-bootstrap\
             &requested_token_type={urn}token-type%3Aaccess_token&scope=orchestration%3Aread%20orchestration%3Aoperate&client_label=Claude%20Classroom"
        );
        let Answer { status, text, .. } = self.send("POST", "/oauth/token", "application/x-www-form-urlencoded", "", &body)?;
        let answer = Json::parse(&text).unwrap_or(Json::Null);
        let token = answer.text("access_token").filter(|t| status == 200 && is_token(t));
        Ok(token.map(|token| (token.into_owned(), answer.integer("expires_in").unwrap_or(0))))
    }

    /// The first question to a server that can have started just now. Whoever is only slow gets more time the second time.
    pub fn first(&self, path: &str) -> Result<(u16, String), String> {
        let start = Instant::now();
        let hasty = T3Api { patience: (FIRST, FIRST), ..T3Api::at(self.address, "") };
        hasty.http("GET", path, "").or_else(|why| if start.elapsed() < FIRST { Err(why) } else { self.http("GET", path, "") })
    }

    /// Status and body.
    pub fn http(&self, method: &str, path: &str, body: &str) -> Result<(u16, String), String> {
        self.send(method, path, JSON, "", body).map(|answer| (answer.status, answer.text))
    }

    /// `mark`: the one of the answer that we have. 304 without a text says that it still holds.
    pub fn get(&self, path: &str, mark: &str) -> Result<Answer, String> {
        if self.is_old { old::get(self, path) } else { self.send("GET", path, JSON, mark, "") }
    }

    /// As it comes.
    fn raw(&self, method: &str, path: &str, body: &str) -> Result<Answer, String> {
        self.send(method, path, JSON, "", body)
    }

    pub fn is_old(&self) -> bool {
        self.is_old
    }

    fn protocol(&self) -> &'static str {
        if self.is_old { OLD_PROTOCOL } else { PROTOCOL }
    }

    fn send(&self, method: &str, path: &str, kind: &str, mark: &str, body: &str) -> Result<Answer, String> {
        let known = if mark.is_empty() { String::new() } else { format!("If-None-Match: {mark}\r\n") };
        // With HTTP 1.0 the answer simply ends where the connection does.
        let mut stream = self.open(&format!(
            "{method} {path} HTTP/1.0\r\nHost: {}\r\n{}{known}\
             x-t3-orchestration-protocol: {}\r\nAccept-Encoding: gzip\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
            self.address,
            self.authorization(),
            self.protocol(),
            body.len()
        ), self.patience)?;
        let head = read_head(&mut stream)?;
        // The date has no parts of a second, so a small difference means nothing.
        let clock = head.date.map(|there| time::now() - there).map(|clock| if clock.abs() < 3 * time::SECOND { 0 } else { clock });
        if head.length.is_some_and(|length| length > MAX_ANSWER) {
            return Err("T3 Code gave an answer that is too large.".into());
        }
        let mut bytes = Vec::new();
        stream.take(MAX_ANSWER).read_to_end(&mut bytes).map_err(explain)?;
        // A line that breaks looks like the end of the answer.
        if head.status != 304 && head.length.is_some_and(|length| (bytes.len() as u64) < length) {
            return Err(explain(io::ErrorKind::UnexpectedEof.into()));
        }
        if head.is_packed {
            bytes = gunzip(&bytes, MAX_ANSWER as usize).ok_or("T3 Code gave an answer that is damaged or too large.")?;
        }
        Ok(Answer { status: head.status, text: String::from_utf8_lossy(&bytes).into_owned(), clock, mark: head.mark })
    }

    /// Calls a method of T3 Code's WebSocket and returns its answer as JSON.
    pub fn call(&self, method: &str, payload: Json) -> Result<String, String> {
        if self.is_old {
            let new = serde_json::from_str(&payload.compact()).unwrap_or(Value::Null);
            let command = if method == "orchestration.dispatchCommand" { old::command(self, &new)?.to_string() } else { return Err(OTHER_VERSION.into()) };
            return self.ask(method, Json::parse(&command)?);
        }
        self.ask(method, payload)
    }

    /// The same in the words of this very T3 Code: nothing is turned into those of an old one.
    pub fn ask(&self, method: &str, payload: Json) -> Result<String, String> {
        let mut stream = self.socket((PATIENCE, PATIENCE))?;
        let no_answer = |e: io::Error| format!("{NO_ANSWER}: {method}: {e}");
        stream.get_mut().patience = PATIENCE;
        stream.get_mut().until = Instant::now() + PATIENCE;
        stream.get_mut().stream.write_all(&request(method, payload)).map_err(no_answer)?;
        let mut message = Vec::new();
        while let Some(text) = read_message(&mut stream, &mut message).map_err(no_answer)? {
            if let Some(answer) = answer_in(&text) {
                return answer.map_err(|why| format!("{method}: {why}"));
            }
        }
        Err(format!("{NO_ANSWER}: {method}"))
    }

    /// Calls a method that goes on telling what happens.
    pub fn follow(&self, method: &str, payload: Json) -> Result<News, String> {
        // An old one is asked again and again instead.
        if self.is_old {
            return Err(OTHER_VERSION.into());
        }
        let mut stream = self.socket(self.patience)?;
        stream.get_mut().stream.write_all(&request(method, payload)).map_err(explain)?;
        Ok(News { stream, message: Vec::new(), heard: Instant::now(), asked: None })
    }

    /// A WebSocket that is open.
    fn socket(&self, patience: (Duration, Duration)) -> Result<BufReader<Line>, String> {
        // The key only shows that the other side speaks WebSocket. Nothing between us keeps answers, so a fixed one will do.
        let mut stream = self.open(&format!(
            "GET /ws?orchestrationProtocol={} HTTP/1.1\r\nHost: {}\r\n{}Upgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: Y2xhdWRlLWNsYXNzcm9vbQ==\r\n\r\n",
            self.protocol(),
            self.address,
            self.authorization()
        ), patience)?;
        let status = read_head(&mut stream)?.status;
        if status != 101 {
            return Err(format!("T3 Code refused the connection ({status})."));
        }
        Ok(stream)
    }

    fn authorization(&self) -> String {
        if self.token.is_empty() { String::new() } else { format!("Authorization: Bearer {}\r\n", self.token) }
    }

    fn open(&self, request: &str, (patience, whole): (Duration, Duration)) -> Result<BufReader<Line>, String> {
        // The program is airgapped, whatever a pairing link says.
        let ip = self.address.ip();
        if !near::is_near(ip) && !(self.is_confirmed && near::is_one_computer(ip)) {
            return Err(near::TOO_FAR.into());
        }
        let connect = || {
            let mut stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(2))?;
            stream.set_write_timeout(Some(patience))?;
            stream.set_nodelay(true)?;
            stream.write_all(request.as_bytes())?;
            Ok(BufReader::new(Line { stream, patience, until: Instant::now() + whole }))
        };
        connect().map_err(explain)
    }
}

/// A connection on which nobody can keep us waiting: neither with silence nor with a drop now and then.
struct Line {
    stream: TcpStream,
    patience: Duration,
    until: Instant,
}

impl Read for Line {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now()).min(self.patience);
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(into)
    }
}

/// What T3 Code tells by itself, as soon as it happens.
pub struct News {
    stream: BufReader<Line>,
    message: Vec<u8>,
    heard: Instant,
    /// When we asked whether it is still there.
    asked: Option<Instant>,
}

/// Why there are no more news.
#[derive(Debug, PartialEq)]
pub enum Silent {
    /// The connection was closed.
    Closed,
    /// Nothing comes any more. Nobody knows whether anybody is there.
    Lost,
    /// T3 Code does not want to tell us.
    Refused(String),
}

impl News {
    /// All that has come, or nothing if so much time has passed. `quiet`: after so long without a word it asks whether anybody is there.
    pub fn wait(&mut self, patience: Duration, quiet: Duration) -> Result<Vec<Value>, Silent> {
        let until = Instant::now() + patience;
        let mut values = Vec::new();
        loop {
            // First only a look whether there is something, so no message is ever cut in two.
            match self.is_there(if values.is_empty() { until } else { Instant::now() }) {
                Ok(true) => {}
                Ok(false) if !values.is_empty() => return Ok(values),
                Ok(false) => {
                    match self.asked {
                        Some(at) if at.elapsed() > SIGN_OF_LIFE => return Err(Silent::Lost),
                        None if self.heard.elapsed() > quiet => {
                            self.say(r#"{"_tag":"Ping"}"#)?;
                            self.asked = Some(Instant::now());
                        }
                        _ => {}
                    }
                    if Instant::now() >= until {
                        return Ok(values);
                    }
                    continue;
                }
                Err(_) => return Err(Silent::Closed),
            }
            (self.stream.get_mut().patience, self.stream.get_mut().until) = (SILENCE, Instant::now() + WHOLE);
            let text = match read_message(&mut self.stream, &mut self.message) {
                Ok(Some(text)) => text,
                Ok(None) => return Err(Silent::Closed),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => return Err(Silent::Lost),
                Err(_) => return Err(Silent::Closed),
            };
            (self.heard, self.asked) = (Instant::now(), None);
            if let Some(end) = answer_in(&text) {
                return Err(Silent::Refused(end.err().unwrap_or_default()));
            }
            let Ok(Value::Object(mut message)) = serde_json::from_str(&text) else { continue };
            if message.get("_tag").is_none_or(|tag| tag != "Chunk") {
                continue;
            }
            // It sends the next one only after that.
            self.say(r#"{"_tag":"Ack","requestId":"1"}"#)?;
            if let Some(Value::Array(more)) = message.remove("values") {
                values.extend(more);
            }
            // Whoever talks without end is heard later. Meanwhile the others shall know what we have.
            if values.len() > 500 {
                return Ok(values);
            }
        }
    }

    fn say(&mut self, words: &str) -> Result<(), Silent> {
        self.stream.get_mut().stream.write_all(&frame(1, words.as_bytes())).map_err(|_| Silent::Closed)
    }

    fn is_there(&mut self, until: Instant) -> io::Result<bool> {
        if !self.stream.buffer().is_empty() {
            return Ok(true);
        }
        let left = until.saturating_duration_since(Instant::now());
        let stream = &self.stream.get_ref().stream;
        let found = if left.is_zero() {
            // Windows would wait for half a second, however short the time is.
            stream.set_nonblocking(true)?;
            let found = stream.peek(&mut [0]);
            stream.set_nonblocking(false)?;
            found
        } else {
            stream.set_read_timeout(Some(left))?;
            stream.peek(&mut [0])
        };
        match found {
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => Ok(true),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// The start of a call on a WebSocket. There is only one on each.
fn request(method: &str, payload: Json) -> Vec<u8> {
    let request = Json::Object(vec![
        ("_tag".into(), Json::string("Request")),
        ("id".into(), Json::string("1")),
        ("tag".into(), Json::string(method)),
        ("payload".into(), payload),
        ("headers".into(), Json::List(Vec::new())),
    ]);
    frame(1, request.compact().as_bytes())
}

/// The next text. None: the other side has ended the conversation. `begun`: what has come of it.
fn read_message(stream: &mut BufReader<Line>, begun: &mut Vec<u8>) -> io::Result<Option<String>> {
    loop {
        let (kind, is_last, part) = read_frame(stream)?;
        match kind {
            0 | 1 => begun.extend_from_slice(&part),
            8 => return Ok(None),
            9 => stream.get_mut().stream.write_all(&frame(10, &part))?,
            _ => {}
        }
        if begun.len() as u64 > MAX_ANSWER {
            return Err(io::Error::other("the answer is too large"));
        }
        if kind <= 1 && is_last {
            return Ok(Some(String::from_utf8_lossy(&std::mem::take(begun)).into_owned()));
        }
    }
}

/// Whether T3 Code also, or only, runs Claude Code in the Linux of Windows. That one has a home of its own, without our hooks.
pub fn uses_wsl(home: &Path) -> bool {
    let read = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(home.join("userdata").join("desktop-settings.json")).ok()?).ok();
    cfg!(any(windows, test)) && read().is_some_and(|s| s["wslOnly"] == true || s["wslBackendEnabled"] == true || (s["wslBackendEnabled"].is_null() && s["wslMode"] == "wsl"))
}

fn explain(e: io::Error) -> String {
    format!("{NOT_REACHED}: {e}")
}

/// Whether it speaks the old protocol. None: it is one that we do not know.
fn is_old(about: &Json) -> Option<bool> {
    // The first ones did not say it.
    let version = about.get("orchestrationProtocolVersion").map_or_else(|| OLD_PROTOCOL.into(), Json::compact);
    [OLD_PROTOCOL, PROTOCOL].contains(&&*version).then(|| version == OLD_PROTOCOL)
}

fn port_in(runtime: &str) -> Option<u16> {
    let runtime = Json::parse(runtime).ok()?;
    runtime.integer("port").and_then(|p| u16::try_from(p).ok()).filter(|p| *p != 0)
}

/// T3 Code's own command hands out a key for a few minutes. It is never saved.
/// The command can be from another version than the server, for example after somebody went back to an old one. Its keys are worth nothing then, so
/// the next command is tried. If none is good, the first key has to do.
fn new_token(commands: Vec<Command>, is_old: bool, is_good: impl Fn(&str) -> bool) -> Result<String, String> {
    let mut first = None;
    let mut problem = "T3 Code's command \"t3\" was not found. Update T3 Code and open it once.".to_owned();
    for command in commands {
        match token_from(command, is_old) {
            Ok(token) if is_good(&token) => return Ok(token),
            Ok(token) => first = first.or(Some(token)),
            Err(why) => problem = why,
        }
    }
    first.ok_or(problem)
}

fn token_from(mut command: Command, is_old: bool) -> Result<String, String> {
    command.args(["auth", "session", "issue", "--ttl", "5m", "--label", "Claude Classroom", "--token-only"]);
    // An old one cannot limit what a key is good for.
    command.args(SCOPES.iter().filter(|_| !is_old).flat_map(|scope| ["--scope", scope]));
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("t3 could not be started: {e}"))?;
    let start = Instant::now();
    // The key is short, so it fits into the pipe before anybody reads it.
    while start.elapsed() < KEY_PATIENCE {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Ok(Some(_)) => {
                let mut text = String::new();
                child.stdout.take().map(|out| out.take(10_000).read_to_string(&mut text));
                let token = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or_default();
                return if is_token(token) { Ok(token.to_owned()) } else { Err("T3 Code did not give out a key.".into()) };
            }
            Err(_) => break,
        }
    }
    restart::end_all(&mut child);
    Err("T3 Code's command \"t3\" did not answer.".into())
}

/// It goes into a header.
fn is_token(token: &str) -> bool {
    (21..4000).contains(&token.len()) && token.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// "Mon, 28 Dec 2026 14:26:45 GMT"
fn read_date(text: &str) -> Option<Time> {
    let words: Vec<&str> = text.split([' ', ':']).filter(|w| !w.is_empty()).collect();
    let [_, day, month, year, hour, minute, second, "GMT"] = words[..] else { return None };
    let month = time::MONTHS.iter().position(|m| m.get(..3) == Some(month))? as u32 + 1;
    time::from_parts(year.parse().ok()?, month, day.parse().ok()?, hour.parse().ok()?, minute.parse().ok()?, second.parse().ok()?, 0)
}

struct Head {
    status: u16,
    date: Option<Time>,
    length: Option<u64>,
    is_packed: bool,
    mark: String,
}

/// What follows the head stays in the reader.
fn read_head(stream: &mut BufReader<Line>) -> Result<Head, String> {
    let mut head = Vec::new();
    let mut limited = stream.take(64 << 10);
    loop {
        let before = head.len();
        limited.read_until(b'\n', &mut head).map_err(explain)?;
        match head.get(before..) {
            Some(b"\r\n" | b"\n") => break,
            Some([.., b'\n']) => {}
            _ => return Err(explain(io::ErrorKind::UnexpectedEof.into())),
        }
    }
    let head = String::from_utf8_lossy(&head);
    let status = head.split_ascii_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or("T3 Code gave an answer that is not HTTP.")?;
    let lines = || head.lines().filter_map(|l| l.split_once(':'));
    let value = |wanted: &str| lines().find(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| value.trim());
    // It goes back into a header.
    let mark = value("etag").filter(|m| m.len() < 200 && m.bytes().all(|b| b.is_ascii_graphic()));
    Ok(Head { status, date: value("date").and_then(read_date), length: value("content-length").and_then(|l| l.parse().ok()),
        is_packed: value("content-encoding") == Some("gzip"), mark: mark.unwrap_or_default().into() })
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
        return Some(Err(NOT_KNOWN.into()));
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

    /// Somebody went from 0.1.0 back to 0.0.45, whose app has no such command. That of 0.1.0 is still there.
    #[cfg(unix)]
    #[test]
    fn a_key_of_another_version_is_not_used() {
        let says = |text: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", &format!("echo {text}")]);
            command
        };
        let (wrong, good) = ("wrong-key-of-another-version", "good-key-of-this-very-version");
        let key = |commands: &[&str]| new_token(commands.iter().map(|text| says(text)).collect(), true, |token| token == good);
        assert_eq!(Ok(good.to_owned()), key(&["no", wrong, good]));
        assert_eq!(Ok(wrong.to_owned()), key(&[wrong, "no"]), "perhaps it only does not say that it takes it");
        assert!(key(&["no"]).is_err() && key(&[]).is_err());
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
    fn dates_of_answers_are_understood() {
        assert_eq!(time::parse("2026-12-28T14:26:45Z"), read_date("Mon, 28 Dec 2026 14:26:45 GMT"));
        for bad in ["", "now", "Mon, 28 Dec 2026 14:26:45", "Mon, 99 Dec 2026 14:26:45 GMT", "Mon, 28 Dez 2026 14:26:45 GMT"] {
            assert_eq!(None, read_date(bad), "{bad}");
        }
    }

    #[test]
    fn never_calls_the_internet() {
        let far = T3Api::at("8.8.8.8:80".parse().unwrap(), "");
        assert_eq!(Err(near::TOO_FAR.into()), far.http("GET", "/", ""));
        assert!(far.about().is_err_and(|e| e == near::TOO_FAR));
        let all = T3Api::at("224.0.0.1:80".parse().unwrap(), "").confirmed(true);
        assert_eq!(Err(near::TOO_FAR.into()), all.http("GET", "/", ""));
    }

    #[test]
    fn the_port_is_read_carefully() {
        assert_eq!(Some(3773), port_in(r#"{"port":3773}"#));
        for bad in ["", "{}", r#"{"port":0}"#, r#"{"port":70000}"#, r#"{"port":"1"}"#] {
            assert_eq!(None, port_in(bad));
        }
    }
}
