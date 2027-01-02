//! The helper's web server, for this computer only. Every program and every web page that is open here can reach it, so nothing is done
//! without the secret, and everything has a limit. Each connection has a thread and one request.
//!
//! It does not share the code of the app's hub: that one is for sealed messages of strangers on the network, this one for browsers.

use super::page;
use super::room::{lock, Room};
use super::settings::Settings;
use crate::{failures, log};
use classroom_core::envelope::{self, Key, MAX_BYTES, REPORT_PATH};
use classroom_core::room_state::RoomAct;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::hint::black_box;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, Builder, JoinHandle};
use std::time::{Duration, Instant};

/// Connections that have not shown the secret, or never will. When there are more, the oldest has to leave: a real request is quick.
const MAX_STRANGERS: usize = 32;
/// Requests with the right secret that are being answered, without the open pages.
const MAX_BUSY: usize = 32;
/// The browser sends the cookies of all other programs on this computer along.
const MAX_HEAD: usize = 32 * 1024;
const MAX_ACT: usize = 128 * 1024; // Four long answers, in letters of several bytes.
/// A question about the program, with the last answers.
const MAX_ASK: usize = 96 * 1024;
/// What the page says about something that went wrong in it.
const MAX_FAILURE: usize = 16 * 1024;
const HEAD_TIME: Duration = Duration::from_secs(3);
const BODY_TIME: Duration = Duration::from_secs(3);
const ANSWER_TIME: Duration = Duration::from_secs(10);
const SIGN_OF_LIFE: Duration = Duration::from_secs(15);
/// Memory is only touched when it is needed, so this costs next to nothing.
const STACK: usize = 256 * 1024;
const COOKIE: &str = "classroom";
const NO_KEY: &str = "This address needs the key of this installation. Open Claude Classroom in T3 Code, or use the address that \"claude-reporter plugin url\" prints.";

pub struct Server {
    shared: Arc<Shared>,
    listening: Option<JoinHandle<()>>,
}

struct Shared {
    room: Arc<Room>,
    port: u16,
    secret: String,
    key: Key,
    strangers: Mutex<Strangers>,
    busy: AtomicUsize,
}

/// How many connections there were, and those of them that are strangers.
type Strangers = (u64, VecDeque<(u64, Arc<TcpStream>)>);

impl Server {
    /// Fails if the port is taken.
    pub fn start(room: Arc<Room>, settings: &Settings) -> io::Result<Server> {
        let key = envelope::parse_key(&settings.key).map_err(io::Error::other)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, settings.port))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared { room, port, secret: settings.secret.clone(), key, strangers: Mutex::default(), busy: AtomicUsize::new(0) });
        let mine = shared.clone();
        let listening = Builder::new().stack_size(STACK).spawn(move || accept(&listener, &mine))?;
        Ok(Server { shared, listening: Some(listening) })
    }

    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.shared.port
    }
}

/// Afterwards the port is free.
impl Drop for Server {
    fn drop(&mut self) {
        self.shared.room.stop();
        // A connection wakes up the thread that waits for one.
        let is_awake = TcpStream::connect((Ipv4Addr::LOCALHOST, self.shared.port)).is_ok();
        if let (Some(thread), true) = (self.listening.take(), is_awake) {
            let _ = thread.join();
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    loop {
        let next = listener.accept();
        if shared.room.is_stopping() {
            return;
        }
        let Ok((stream, _)) = next else {
            sleep(Duration::from_millis(20)); // The system has run out of something. Do not spin.
            continue;
        };
        let stream = Arc::new(stream);
        let id = {
            let mut strangers = lock(&shared.strangers);
            if strangers.1.len() >= MAX_STRANGERS {
                if let Some((_, oldest)) = strangers.1.pop_front() {
                    let _ = oldest.shutdown(Shutdown::Both); // Which also ends its thread.
                }
            }
            strangers.0 += 1;
            let id = strangers.0;
            strangers.1.push_back((id, stream.clone()));
            id
        };
        let mine = shared.clone();
        let started = Builder::new().stack_size(STACK).spawn(move || {
            mine.serve(&stream, id);
            mine.is_known(id);
        });
        if started.is_err() {
            shared.is_known(id); // This also hangs up.
        }
    }
}

/// An answer without content, or why there is none.
type Status = u16;

struct Request {
    method: String,
    path: String,
    query: String,
    host: String,
    origin: Option<String>,
    cookie: String,
    header_key: String,
    length: usize,
    /// What came behind the head.
    body: Vec<u8>,
}

struct Busy<'a>(&'a AtomicUsize);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Shared {
    /// From now on it is no stranger, or it is gone.
    fn is_known(&self, id: u64) {
        lock(&self.strangers).1.retain(|s| s.0 != id);
    }

    fn serve(&self, stream: &TcpStream, id: u64) {
        let _ = stream.set_nodelay(true);
        let request = match read_head(stream) {
            Ok(Some(request)) => request,
            Ok(None) => return, // They are gone, or were silent.
            Err(status) => return refuse(stream, status),
        };
        let (method, path) = (request.method.clone(), request.path.clone());
        if let Err(status) = self.answer(stream, request, id) {
            // A wrong address, or somebody who left in the middle, is nothing that is broken in here.
            if !matches!(status, 403..=405 | 408) {
                log(self.room.state_dir(), &format!("The server answered {status} to {method} {}", classroom_core::text::clean(&path, 60)));
            }
            refuse(stream, status);
        }
    }

    fn answer(&self, stream: &TcpStream, request: Request, id: u64) -> Result<(), Status> {
        // Another name that leads here can belong to a web page that wants to look like us (DNS rebinding).
        let is_mine = |place: &str| ["127.0.0.1", "localhost"].iter().any(|name| place.eq_ignore_ascii_case(&format!("{name}:{}", self.port)));
        if !is_mine(&request.host) {
            return Err(403);
        }
        if request.origin.as_ref().is_some_and(|origin| !origin.strip_prefix("http://").is_some_and(is_mine)) {
            return Err(403);
        }
        let is_get = match request.method.as_str() {
            "GET" => true,
            "POST" => false,
            _ => return Err(405),
        };
        // What the hooks send is sealed with a key of its own, which proves more than the secret.
        if !is_get && request.path == REPORT_PATH {
            let folder = from_query(&request.query, super::FOLDER);
            self.receive(&read_body(stream, request, MAX_BYTES)?)?;
            let is_watched = !folder.is_empty() && self.room.watches(&folder);
            send(stream, if is_watched { 202 } else { 204 }, "", b"");
            return Ok(());
        }
        if !self.knows_secret(&request, is_get) {
            return Err(401);
        }
        self.is_known(id);
        if self.busy.fetch_add(1, Ordering::Relaxed) >= MAX_BUSY {
            self.busy.fetch_sub(1, Ordering::Relaxed);
            return Err(503);
        }
        let busy = Busy(&self.busy);
        match (is_get, request.path.as_str()) {
            (true, "/events") => {
                drop(busy); // Open pages have their own limit.
                self.tell_events(stream)
            }
            // For a page behind a virus scanner that holds back the stream.
            (true, "/state") => {
                self.room.nudge();
                send(stream, 200, "Content-Type: application/json\r\n", self.room.latest().1.as_bytes());
                Ok(())
            }
            (true, "/work") => {
                let hours = from_query(&request.query, "hours").parse().map_err(|_| 400_u16)?;
                send(stream, 200, "Content-Type: application/json\r\n", self.room.work(hours).as_bytes());
                Ok(())
            }
            (true, "/cheer") => {
                send(stream, 200, "Content-Type: text/plain; charset=utf-8\r\n", self.room.cheer().as_bytes());
                Ok(())
            }
            (true, path @ ("/asks" | "/chat")) => {
                let key = decoded(&from_query(&request.query, "key"));
                match if path == "/chat" { self.room.chat(&key) } else { self.room.asks(&key) } {
                    Ok(Some(asks)) => send(stream, 200, "Content-Type: application/json\r\n", asks.as_bytes()),
                    Ok(None) => send(stream, 204, "", b""),
                    Err(words) => send(stream, 503, "Content-Type: text/plain; charset=utf-8\r\n", words.as_bytes()),
                }
                Ok(())
            }
            (true, "/failures") => {
                send(stream, 200, "Content-Type: text/plain; charset=utf-8\r\n", failures::latest(self.room.state_dir()).as_bytes());
                Ok(())
            }
            (false, "/failed") => {
                failures::log_page(self.room.state_dir(), &String::from_utf8_lossy(&read_body(stream, request, MAX_FAILURE)?));
                send(stream, 204, "", b"");
                Ok(())
            }
            (true, "/doc") => {
                let number = from_query(&request.query, "n").parse().map_err(|_| 400_u16)?;
                let doc = self.room.doc(&decoded(&from_query(&request.query, "key")), number).ok_or(404_u16)?;
                send(stream, 200, "Content-Type: text/plain; charset=utf-8\r\n", doc.as_bytes());
                Ok(())
            }
            (true, "/changes") => {
                let part = |name| decoded(&from_query(&request.query, name));
                let (status, words) = self.room.changes(&part("key"), &part("file")).map_or_else(|words| (503, words.to_owned()), |changes| (200, changes));
                send(stream, status, "Content-Type: text/plain; charset=utf-8\r\n", words.as_bytes());
                Ok(())
            }
            (true, path) => {
                let file = page::find(path).ok_or(404_u16)?;
                let mut more = format!("Content-Type: {}\r\nContent-Security-Policy: {}\r\n", file.kind, page::POLICY);
                if file.is_gzip {
                    more += "Content-Encoding: gzip\r\n";
                }
                if same(&from_query(&request.query, "k"), &self.secret) {
                    let _ = write!(more, "Set-Cookie: {COOKIE}={}; Path=/; HttpOnly; SameSite=Strict\r\n", self.secret);
                }
                send(stream, 200, &more, file.content);
                Ok(())
            }
            (false, "/do") => {
                let body = read_body(stream, request, MAX_ACT)?;
                match self.room.act(serde_json::from_slice::<RoomAct>(&body).map_err(|_| 400_u16)?) {
                    Some(words) => send(stream, 200, "Content-Type: text/plain; charset=utf-8\r\n", words.as_bytes()),
                    None => send(stream, 204, "", b""),
                }
                Ok(())
            }
            // Takes many seconds. It ends when they hang up.
            (false, "/ask") => {
                let question = serde_json::from_slice(&read_body(stream, request, MAX_ASK)?).map_err(|_| 400_u16)?;
                let is_wanted = || !has_hung_up(stream) && !self.room.is_stopping();
                let (status, words) = match self.room.answer(&question, &is_wanted) {
                    Ok(answer) => (200, answer),
                    Err(problem) => (503, problem.to_owned()),
                };
                send(stream, status, "Content-Type: text/plain; charset=utf-8\r\n", words.as_bytes());
                Ok(())
            }
            (false, "/tip") => {
                match self.room.next_tip() {
                    Some(tip) => send(stream, 200, "Content-Type: application/json\r\n", tip.as_bytes()),
                    None => send(stream, 204, "", b""),
                }
                Ok(())
            }
            // Asks a Claude, so it takes many seconds as well. Whoever closes the page finds the tips later.
            (false, "/learn") => {
                let (status, words) = match self.room.learn(&|| !self.room.is_stopping()) {
                    Ok(count) => (200, count.to_string()),
                    Err(problem) => (503, problem.to_owned()),
                };
                send(stream, status, "Content-Type: text/plain; charset=utf-8\r\n", words.as_bytes());
                Ok(())
            }
            _ => Err(404),
        }
    }

    /// The secret comes in the cookie, a header or the address. The address is enough to look, but not to do something.
    fn knows_secret(&self, request: &Request, is_get: bool) -> bool {
        let in_cookie = request.cookie.split(';').filter_map(|c| c.trim().split_once('=')).any(|(name, value)| name == COOKIE && same(value, &self.secret));
        in_cookie || same(&request.header_key, &self.secret) || (is_get && same(&from_query(&request.query, "k"), &self.secret))
    }

    fn receive(&self, body: &[u8]) -> Result<(), Status> {
        let report = envelope::open_report(body, &self.key).map_err(|_| 401_u16)?;
        if !self.room.is_clock_acceptable(&report) {
            return Err(409);
        }
        if report.session_id.is_empty() {
            self.room.nudge(); // A test, or something was installed: the helper looks what has changed.
        } else {
            self.room.apply(&report);
        }
        Ok(())
    }

    /// Everybody in the room, now and after each change, until the page is closed.
    fn tell_events(&self, stream: &TcpStream) -> Result<(), Status> {
        let mut viewer = self.room.enter().ok_or(503_u16)?;
        let mut start = head(200, "Content-Type: text/event-stream\r\n", None);
        start += &format!("retry: 1000\nevent: page\ndata: {:x}\n\n", page::version());
        if write_all(stream, start.as_bytes()).is_err() {
            return Ok(());
        }
        let mut sent = 0;
        // Also that there is no trouble: a page that comes back can still show what the helper before this one said.
        let mut noted = None;
        let mut spoke = Instant::now();
        while !self.room.is_stopping() && !has_hung_up(stream) {
            let (number, text) = viewer.latest();
            let trouble = Some(self.room.trouble());
            let told = trouble == noted && number != sent;
            let result = if trouble != noted {
                let (text, stays) = trouble.clone().unwrap_or_default();
                // An empty hint would also take away what the page itself says right now.
                let kind = if stays || noted.is_none() && text.is_empty() { "trouble" } else { "hint" };
                noted = trouble;
                write_all(stream, format!("event: {kind}\ndata: {}\n\n", text.replace(['\r', '\n'], " ")).as_bytes())
            } else if told {
                sent = number;
                write_all(stream, ["data: ", &text, "\n\n"].concat().as_bytes()) // In one, so that the browser wakes up once.
            } else if spoke.elapsed() >= SIGN_OF_LIFE {
                write_all(stream, b"event: beat\ndata: 1\n\n")
            } else {
                viewer.wait();
                continue;
            };
            if result.is_err() {
                break;
            }
            spoke = Instant::now();
            if told {
                viewer.pause(); // The first change is told at once. What follows so soon after a message is one message.
            }
        }
        Ok(())
    }
}

/// Takes the same time whatever is wrong with the guess.
fn same(guess: &str, secret: &str) -> bool {
    guess.len() == secret.len() && black_box(guess.bytes().zip(secret.bytes()).fold(0, |all, (a, b)| black_box(all | (a ^ b)))) == 0
}

fn from_query(query: &str, name: &str) -> String {
    let query = query.split('#').next().unwrap_or_default();
    query.split('&').filter_map(|part| part.split_once('=')).find(|part| part.0 == name).map_or("", |part| part.1).into()
}

/// Without the percent signs of an address.
fn decoded(text: &str) -> String {
    let (mut bytes, mut rest) = (Vec::new(), text.as_bytes());
    let digit = |b: u8| char::from(b).to_digit(16);
    while let Some((first, after)) = rest.split_first() {
        rest = after;
        match (first, after) {
            (b'%', [a, b, more @ ..]) if digit(*a).is_some() && digit(*b).is_some() => {
                bytes.push((digit(*a).unwrap_or(0) * 16 + digit(*b).unwrap_or(0)) as u8);
                rest = more;
            }
            (b'+', _) => bytes.push(b' '),
            _ => bytes.push(*first),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn has_hung_up(stream: &TcpStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return true;
    }
    let gone = match stream.peek(&mut [0]) {
        Ok(count) => count == 0,
        Err(e) => !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
    };
    stream.set_nonblocking(false).is_err() || gone
}

/// Reads what has come until `end`. None if nothing more comes.
fn read_some(mut stream: &TcpStream, part: &mut [u8], end: Instant) -> Option<usize> {
    loop {
        let left = end.checked_duration_since(Instant::now()).filter(|l| !l.is_zero())?;
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(part) {
            Ok(0) => return None,
            Ok(count) => return Some(count),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// None if they hung up, or were too slow.
fn read_head(stream: &TcpStream) -> Result<Option<Request>, Status> {
    let end = Instant::now() + HEAD_TIME;
    let mut all = Vec::new();
    let mut part = [0; 4096];
    loop {
        let Some(count) = read_some(stream, &mut part, end) else { return Ok(None) };
        let before = all.len();
        all.extend_from_slice(part.get(..count).unwrap_or_default());
        // The end of the head can lie across two parts.
        let from = before.saturating_sub(3);
        if let Some(at) = memchr::memmem::find(all.get(from..).unwrap_or_default(), b"\r\n\r\n") {
            let body = all.split_off(from + at + 4);
            all.truncate(from + at);
            return if all.len() > MAX_HEAD { Err(431) } else { parse_head(&all, body).map(Some) };
        }
        if all.len() > MAX_HEAD {
            return Err(431);
        }
    }
}

/// Strict: whatever could be understood in two ways is refused.
fn parse_head(head: &[u8], body: Vec<u8>) -> Result<Request, Status> {
    let head = String::from_utf8_lossy(head);
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let mut words = first.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) = (words.next(), words.next(), words.next(), words.next()) else { return Err(400) };
    if !target.starts_with('/') || !first.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err(400);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (mut host, mut origin, mut length) = (None, None, None);
    let (mut cookie, mut header_key) = (String::new(), String::new());
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400_u16)?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.!#$%&'*+^`|~".contains(&b)) || value.contains(['\r', '\n', '\0']) {
            return Err(400);
        }
        let value = value.trim();
        let is_first = match name.to_ascii_lowercase().as_str() {
            "host" => host.replace(value.to_owned()).is_none(),
            "origin" => origin.replace(value.to_owned()).is_none(),
            "content-length" => {
                let number = value.parse::<usize>().ok().filter(|_| value.bytes().all(|b| b.is_ascii_digit()));
                // Far too much is too much, however long the number is.
                let number = number.or_else(|| (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())).then_some(usize::MAX));
                length.replace(number.ok_or(400_u16)?).is_none()
            }
            "transfer-encoding" => return Err(411),
            "cookie" => {
                cookie = cookie + value + ";";
                true
            }
            "x-classroom-key" => {
                header_key = value.into();
                true
            }
            _ => true,
        };
        if !is_first {
            return Err(400);
        }
    }
    Ok(Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        host: host.ok_or(400_u16)?,
        origin,
        cookie,
        header_key,
        length: length.unwrap_or(0),
        body,
    })
}

fn read_body(stream: &TcpStream, request: Request, max: usize) -> Result<Vec<u8>, Status> {
    if request.length > max {
        return Err(413);
    }
    let end = Instant::now() + BODY_TIME;
    let mut body = request.body;
    let mut part = [0; 4096];
    while body.len() < request.length {
        let count = read_some(stream, &mut part, end).ok_or(408_u16)?;
        body.extend_from_slice(part.get(..count).unwrap_or_default());
    }
    body.truncate(request.length);
    Ok(body)
}

/// Whoever reads slowly has this long for all of it, not for each part.
fn write_all(mut stream: &TcpStream, mut bytes: &[u8]) -> io::Result<()> {
    let end = Instant::now() + ANSWER_TIME;
    while !bytes.is_empty() {
        let left = end.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()).ok_or(ErrorKind::TimedOut)?;
        stream.set_write_timeout(Some(left))?;
        match stream.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => bytes = bytes.get(count..).unwrap_or_default(),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn head(status: Status, more: &str, length: Option<usize>) -> String {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    };
    let length = length.map_or(String::new(), |l| format!("Content-Length: {l}\r\n"));
    // The address has the secret in it, so it is told to nobody but us, and nothing is kept.
    format!(
        "HTTP/1.1 {status} {reason}\r\n{more}{length}Connection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
        X-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\n\r\n"
    )
}

fn send(stream: &TcpStream, status: Status, more: &str, content: &[u8]) {
    let head = head(status, more, (status != 204).then_some(content.len()));
    let _ = write_all(stream, head.as_bytes()).and_then(|()| write_all(stream, content)); // Or they are gone.
}

fn refuse(stream: &TcpStream, status: Status) {
    let text = if status == 401 { NO_KEY } else { "" };
    send(stream, status, if status == 405 { "Allow: GET, POST\r\nContent-Type: text/plain\r\n" } else { "Content-Type: text/plain\r\n" }, text.as_bytes());
    // Hanging up while they still send would destroy the answer before they have read it.
    let _ = stream.shutdown(Shutdown::Write);
    let end = Instant::now() + Duration::from_secs(1);
    let mut part = [0; 4096];
    while read_some(stream, &mut part, end).is_some() {}
}
