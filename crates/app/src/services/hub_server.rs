//! Receives encrypted reports from the other computers and hands them to the store.
//!
//! A small HTTP/1.1 server of our own, with one thread per connection. Anyone on the network can reach it, so everything has a
//! limit: how many connections there are, how much one may send, and how long it may take. When all places are taken, others
//! wait in a queue, and who says nothing has to leave. It is always the turn of the computer that has the fewest places, so
//! one that holds many can only keep itself out.

use std::collections::{BTreeSet, VecDeque};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use classroom_core::envelope::{self, Key, Refusal};
use classroom_core::{near, text, time, Ask, AskDesk, Prompt, PromptDesk, Ready, SessionStore, Time};

use super::{app_settings::AppSettings, lock};

/// Connections that are still sending. A report takes milliseconds.
const MAX_READERS: usize = 64;
/// Connections that wait for a place. They cost no thread.
const MAX_QUEUE: usize = 256;
/// Connections with a question that waits for the person. They come from someone who knows the pairing key.
const MAX_ASKERS: usize = 128;
const MAX_ASKERS_EACH: usize = 64;
/// Who is silent for this long may lose the place when others wait. Even who sends must be done some time.
const QUIET: Duration = Duration::from_millis(100);
const LONG: Duration = Duration::from_secs(1);

/// Reporters use a new connection each time, so nobody needs to stay. This frees places that are only held.
const HEAD_TIME: Duration = Duration::from_secs(5);
/// A body may take this long, and from then on it must have come at this many bytes per second.
const BODY_GRACE: Duration = Duration::from_secs(3);
const BODY_RATE: f64 = 1000.0;
const MAX_LINE: usize = 8 * 1024;
const MAX_HEAD: usize = 32 * 1024;
const MAX_HEADERS: usize = 100;
/// Memory is only touched when it is needed, so this costs next to nothing.
const STACK: usize = 256 * 1024;

pub type Refused = Box<dyn Fn(String) + Send + Sync>;

pub struct HubServer {
    shared: Arc<Shared>,
    port: u16,
    listening: Vec<JoinHandle<()>>,
}

struct Shared {
    key: Key,
    store: Arc<SessionStore>,
    desk: Arc<AskDesk>,
    prompts: Arc<PromptDesk>,
    refused: Refused,
    refused_at: Mutex<Option<Instant>>,
    stopping: AtomicBool,
    /// Advanced monitoring is off, so Claude need not be asked for tips.
    no_tips: AtomicBool,
    places: Mutex<Places>,
    /// When they were sent, and the start of each message (its nonce, which is never used twice).
    known: Mutex<BTreeSet<(Time, [u8; 12])>>,
}

#[derive(Default)]
struct Places {
    next: u64,
    readers: Vec<Reader>,
    askers: Vec<(u64, IpAddr)>,
    queue: VecDeque<(Arc<TcpStream>, IpAddr)>,
}

struct Reader {
    id: u64,
    who: IpAddr,
    stream: Arc<TcpStream>,
    since: Instant,
    heard: Instant,
    evicted: bool,
}

impl HubServer {
    /// Fails when the port cannot be used. Call it again to try again. `refused` is called on a server thread when a computer
    /// reports but cannot be accepted, with the reason, and at most once per second.
    pub fn start(store: Arc<SessionStore>, desk: Arc<AskDesk>, prompts: Arc<PromptDesk>, settings: &AppSettings, refused: Refused) -> io::Result<Self> {
        let key = envelope::parse_key(&settings.key).map_err(|e| io::Error::new(ErrorKind::InvalidInput, e))?;
        let listeners = listen(settings.port)?;
        let port = listeners.first().ok_or(ErrorKind::AddrNotAvailable)?.local_addr()?.port();
        let shared = Arc::new(Shared {
            key,
            store,
            desk,
            prompts,
            refused,
            refused_at: Mutex::default(),
            stopping: AtomicBool::new(false),
            no_tips: AtomicBool::new(!settings.monitoring),
            places: Mutex::default(),
            known: Mutex::default(),
        });
        let mut server = Self { shared, port, listening: Vec::new() };
        for listener in listeners {
            let shared = server.shared.clone();
            // If one fails, dropping the server stops the others.
            server.listening.push(Builder::new().name("hub".into()).stack_size(STACK).spawn(move || accept(&listener, &shared))?);
        }
        Ok(server)
    }

    /// The computers hear of it with their next report.
    pub fn set_monitoring(&self, on: bool) {
        self.shared.no_tips.store(!on, Ordering::Relaxed);
    }

    /// Where it really listens: for tests, which let the system choose.
    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for HubServer {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        {
            let mut places = lock(&self.shared.places);
            places.queue.clear();
            for reader in &places.readers {
                let _ = reader.stream.shutdown(Shutdown::Both);
            }
        }
        // A connection wakes up those that wait for one. Afterwards the port is free again.
        for address in [IpAddr::from(Ipv4Addr::LOCALHOST), IpAddr::from(Ipv6Addr::LOCALHOST)] {
            let _ = TcpStream::connect_timeout(&SocketAddr::new(address, self.port), Duration::from_millis(300));
        }
        for thread in self.listening.drain(..) {
            let _ = thread.join();
        }
    }
}

/// On all addresses, old and new kind. Some systems listen to both at once, Windows only if it is asked in a way that Rust does
/// not offer, so there it takes two.
fn listen(port: u16) -> io::Result<Vec<TcpListener>> {
    let v6 = match TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)) {
        Ok(listener) => listener,
        Err(e) if e.kind() == ErrorKind::AddrInUse => return Err(e),
        Err(_) => return Ok(vec![TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?]), // This computer has no IPv6.
    };
    match TcpListener::bind((Ipv4Addr::UNSPECIFIED, v6.local_addr()?.port())) {
        Ok(v4) => Ok(vec![v6, v4]),
        // The first one has it already.
        Err(e) if e.kind() == ErrorKind::AddrInUse && !cfg!(windows) => Ok(vec![v6]),
        Err(e) => Err(e),
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    loop {
        let next = listener.accept();
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let Ok((stream, address)) = next else {
            // It hung up already, or the system has run out of something. Do not spin.
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        // Whoever visits from the internet gets no answer at all.
        if !stream.local_addr().is_ok_and(|own| near::is_neighbour(address.ip(), own.ip())) {
            continue;
        }
        let fits = lock(&shared.places).enqueue(stream, address.ip().to_canonical());
        shared.serve_next();
        if !fits {
            // Slow down: the system keeps others waiting, which is kinder than hanging up.
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Who counts as one: a computer has very many addresses of the new kind, but one network.
fn group(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => Ipv6Addr::from((u128::from(v6) >> 64) << 64).into(),
    }
}

impl Shared {
    /// Starts a thread for the next in the queue, if there is a place.
    fn serve_next(self: &Arc<Self>) {
        let Some(first) = self.take_next() else { return };
        let shared = self.clone();
        // If there is no thread, this frees the place and hangs up.
        let _ = Builder::new().stack_size(STACK).spawn(move || {
            let mut next = Some(first);
            while let Some((stream, place)) = next {
                Connection { stream: &stream, place, buffer: Vec::new(), read: 0 }.serve();
                next = shared.take_next();
            }
        });
    }

    fn take_next(self: &Arc<Self>) -> Option<(Arc<TcpStream>, Place)> {
        let mut places = lock(&self.places);
        if self.stopping.load(Ordering::SeqCst) || places.readers.len() >= MAX_READERS {
            return None;
        }
        // Whoever has the fewest places, and there the oldest.
        let at = places.queue.iter().enumerate().min_by_key(|(_, waiting)| places.count(group(waiting.1)))?.0;
        let (stream, ip) = places.queue.remove(at)?;
        places.next += 1;
        let (id, now) = (places.next, Instant::now());
        places.readers.push(Reader { id, who: group(ip), stream: stream.clone(), since: now, heard: now, evicted: false });
        drop(places);
        Some((stream, Place { shared: self.clone(), id, ip }))
    }

    fn refuse(&self, reason: String) {
        {
            // Someone who sends nonsense all the time must not keep the window busy.
            let mut at = lock(&self.refused_at);
            if at.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
                return;
            }
            *at = Some(Instant::now());
        }
        (self.refused)(reason);
    }

    /// False for a message that came before: anyone who listens on the network can send it again without knowing the key. Only for
    /// messages with a good key and clock. Those that are too old for the clock need not be remembered.
    fn is_first(&self, sent_at: Time, body: &[u8]) -> bool {
        let Some(nonce) = body.first_chunk() else { return false };
        let mut known = lock(&self.known);
        let old = time::now() - SessionStore::MAX_CLOCK_DIFFERENCE;
        while known.first().is_some_and(|first| first.0 < old) {
            known.pop_first();
        }
        known.insert((sent_at, *nonce))
    }

    /// Refuses what was sent with a wrong clock, or came before.
    fn check_time(&self, sent_at: Time, body: &[u8]) -> Result<(), End> {
        let is_now = sent_at.saturating_sub(time::now()).saturating_abs() <= SessionStore::MAX_CLOCK_DIFFERENCE;
        if is_now && self.is_first(sent_at, body) { Ok(()) } else { Err(End::Status(409)) }
    }

    fn receive(&self, body: &[u8], ip: IpAddr) -> u16 {
        let report = match envelope::open_report(body, &self.key) {
            Ok(report) => report,
            Err(Refusal::NotAReport) => {
                self.refuse(format!("The computer at {ip} uses another pairing key. Run the install command there again."));
                return 401;
            }
            // Made by something else that knows the key.
            Err(Refusal::Incomplete) => return 400,
        };
        if !self.store.is_clock_acceptable(&report) {
            self.refuse("The clock of a connected computer is off by more than 10 minutes. Turn on automatic time there and here.".into());
            return 409;
        }
        // An empty session id is a connection test.
        if !report.session_id.is_empty() && self.is_first(report.sent_at, body) {
            self.store.apply(&report);
        }
        204
    }
}

impl Reader {
    fn is_idle(&self) -> bool {
        self.heard.elapsed() >= QUIET || self.since.elapsed() >= LONG
    }
}

impl Places {
    fn count(&self, who: IpAddr) -> usize {
        self.readers.iter().filter(|r| r.who == who).count()
    }

    /// False if someone had to leave for it.
    fn enqueue(&mut self, stream: TcpStream, ip: IpAddr) -> bool {
        self.queue.push_back((Arc::new(stream), ip));
        let fits = self.queue.len() <= MAX_QUEUE;
        if !fits {
            // The latest from the computer that has the most in it.
            let count = |who| self.queue.iter().filter(|w| group(w.1) == who).count();
            if let Some((at, _)) = self.queue.iter().enumerate().max_by_key(|(_, w)| count(group(w.1))) {
                self.queue.remove(at);
            }
        }
        if self.readers.len() >= MAX_READERS {
            self.evict();
        }
        fits
    }

    /// Hangs up on one that is silent or takes long, from the computer that has the most places, and there on the oldest.
    fn evict(&mut self) {
        let idle = self.readers.iter().filter(|r| !r.evicted && r.is_idle());
        let id = idle.max_by_key(|r| (self.count(r.who), r.since.elapsed())).map(|r| r.id);
        if let Some(reader) = self.readers.iter_mut().find(|r| Some(r.id) == id) {
            reader.evicted = true;
            let _ = reader.stream.shutdown(Shutdown::Both);
        }
    }

    /// The same, for a connection that looks after itself: whether it should leave now.
    fn is_in_the_way(&self, id: u64) -> bool {
        if self.queue.is_empty() || self.readers.len() < MAX_READERS {
            return false;
        }
        let Some(reader) = self.readers.iter().find(|r| r.id == id) else { return false };
        let count = self.count(reader.who);
        reader.evicted || (reader.is_idle() && self.readers.iter().all(|r| self.count(r.who) <= count))
    }
}

/// Frees itself.
struct Place {
    shared: Arc<Shared>,
    id: u64,
    ip: IpAddr,
}

impl Place {
    fn with(&self, change: impl FnOnce(&mut Reader)) {
        if let Some(reader) = lock(&self.shared.places).readers.iter_mut().find(|r| r.id == self.id) {
            change(reader);
        }
    }

    /// From now on it waits for the person, for which there are other places. False if they are all taken.
    fn wait_for_person(&self) -> bool {
        let who = group(self.ip);
        let mut places = lock(&self.shared.places);
        if places.askers.len() >= MAX_ASKERS || places.askers.iter().filter(|a| a.1 == who).count() >= MAX_ASKERS_EACH {
            return false;
        }
        places.readers.retain(|r| r.id != self.id);
        places.askers.push((self.id, who));
        drop(places);
        self.shared.serve_next();
        true
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut places = lock(&self.shared.places);
        places.readers.retain(|r| r.id != self.id);
        places.askers.retain(|a| a.0 != self.id);
    }
}

/// Why a connection ends.
enum End {
    /// They are gone, or were silent.
    Close,
    /// They get this status first.
    Status(u16),
}

impl From<io::Error> for End {
    fn from(_: io::Error) -> Self {
        End::Close
    }
}

/// Until when something has to be here.
#[derive(Clone, Copy)]
enum Limit {
    Time(Instant),
    Rate { start: Instant, received: usize },
}

impl Limit {
    fn left(self) -> Duration {
        match self {
            Limit::Time(end) => end.saturating_duration_since(Instant::now()),
            Limit::Rate { start, received } => BODY_GRACE.max(Duration::from_secs_f64(received as f64 / BODY_RATE)).saturating_sub(start.elapsed()),
        }
    }
}

#[derive(Clone, Copy)]
enum Target {
    Report,
    Ask,
    Prompt,
}

enum Length {
    Known(usize),
    Chunked,
}

struct Head {
    target: Target,
    asks_for_tips: bool,
    length: Length,
    /// They wait for our word before they send the body.
    expects: bool,
    stays: bool,
    old: bool,
}

struct Connection<'a> {
    stream: &'a TcpStream,
    place: Place,
    /// What has arrived. The part before `read` is done with.
    buffer: Vec<u8>,
    read: usize,
}

impl Connection<'_> {
    fn serve(mut self) {
        let _ = self.stream.set_write_timeout(Some(HEAD_TIME));
        let _ = self.stream.set_nodelay(true);
        loop {
            match self.request() {
                Ok(true) => {}
                Ok(false) | Err(End::Close) => return,
                Err(End::Status(status)) => {
                    if self.answer(status, None, false, false).is_ok() {
                        self.linger();
                    }
                    return;
                }
            }
        }
    }

    /// Answers one request. True if another may follow.
    fn request(&mut self) -> Result<bool, End> {
        self.place.with(|r| r.since = Instant::now());
        let head = self.head()?;
        let body = self.body(&head)?;
        let status = match head.target {
            Target::Report => match self.place.shared.receive(&body, self.place.ip) {
                204 if head.asks_for_tips && self.place.shared.no_tips.load(Ordering::Relaxed) => 202,
                status => status,
            },
            Target::Ask => return self.wait(body).map(|()| false),
            Target::Prompt => return self.wait_for_prompt(body).map(|()| false),
        };
        drop(body);
        self.answer(status, None, head.stays, head.old)?;
        Ok(head.stays && !self.place.shared.stopping.load(Ordering::SeqCst))
    }

    /// A computer waits for the person's answer. 204 means "ask again", and 410 that it is no longer needed.
    fn wait(&mut self, body: Vec<u8>) -> Result<(), End> {
        let shared = self.place.shared.clone();
        let ask = envelope::open_ask(&body, &shared.key).filter(|a| text::len(&a.id) == 32 && text::len(&a.text) <= Ask::MAX_TEXT);
        let Some(ask) = ask else { return Err(End::Status(401)) };
        shared.check_time(ask.sent_at, &body)?;
        drop(body);
        let (answer, open) = self.while_connected(|hung_up| shared.desk.receive(ask, hung_up))?;
        match answer {
            Some(answer) => self.answer(200, Some(&envelope::seal_answer(&answer, &shared.key)), false, false)?,
            // The app closes, and nobody has answered: whoever hears nothing asks again when it is back.
            None if shared.stopping.load(Ordering::SeqCst) => return Err(End::Close),
            None => self.answer(if open { 204 } else { 410 }, None, false, false)?,
        }
        Ok(())
    }

    /// A computer is ready to start its finished sessions again. 204 means "nothing yet, ask again".
    fn wait_for_prompt(&mut self, body: Vec<u8>) -> Result<(), End> {
        let shared = self.place.shared.clone();
        let fits = |r: &Ready| [&r.id, &r.reader].iter().all(|id| id.len() == 32);
        let Some(ready) = envelope::open_ready(&body, &shared.key).filter(fits) else { return Err(End::Status(401)) };
        shared.check_time(ready.sent_at, &body)?;
        drop(body);
        match self.while_connected(|hung_up| shared.prompts.receive(ready, hung_up))? {
            Some(prompt) => self.answer(200, Some(&envelope::seal_prompt(&prompt, &shared.key)), false, false)?,
            None => self.answer(204, None, false, false)?,
        }
        Ok(())
    }

    /// Waits for the person, as long as somebody listens.
    fn while_connected<T>(&mut self, wait: impl FnOnce(&dyn Fn() -> bool) -> T) -> Result<T, End> {
        if !self.place.wait_for_person() {
            return Err(End::Status(503));
        }
        // It can take a while, so keep nothing.
        self.buffer = Vec::new();
        self.read = 0;
        self.stream.set_nonblocking(true)?;
        let hung_up = || {
            let gone = match self.stream.peek(&mut [0]) {
                Ok(sent) => sent == 0,
                Err(e) => !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
            };
            gone || self.place.shared.stopping.load(Ordering::SeqCst)
        };
        let result = wait(&hung_up);
        self.stream.set_nonblocking(false)?;
        Ok(result)
    }

    /// Waits for more. Fails with 408 when the time is up, and closes when they hang up or lose their place.
    fn more(&mut self, limit: Limit) -> Result<(), End> {
        if self.read > 0 {
            self.buffer.drain(..self.read);
            self.read = 0;
        }
        let mut part = [0_u8; 4096];
        let count = self.receive(&mut part, limit)?;
        self.buffer.extend_from_slice(part.get(..count).unwrap_or_default());
        Ok(())
    }

    /// At least one byte.
    fn receive(&self, part: &mut [u8], limit: Limit) -> Result<usize, End> {
        let mut patience = QUIET;
        loop {
            let left = limit.left();
            if left.is_zero() {
                return Err(End::Status(408));
            }
            // Never longer than a second, in case a closed connection does not wake us up.
            self.stream.set_read_timeout(Some(left.min(patience).max(Duration::from_millis(1))))?;
            let count = match (&mut &*self.stream).read(part) {
                Ok(0) => return Err(End::Close),
                Ok(count) => count,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => 0,
                Err(_) => return Err(End::Close),
            };
            if lock(&self.place.shared.places).is_in_the_way(self.place.id) {
                return Err(End::Close);
            }
            if count > 0 {
                self.place.with(|r| r.heard = Instant::now());
                return Ok(count);
            }
            patience = LONG;
        }
    }

    fn rest(&self) -> &[u8] {
        self.buffer.get(self.read..).unwrap_or_default()
    }

    /// The next line without its end. `max` is how many bytes may still come, and shrinks.
    fn line(&mut self, limit: Limit, max: &mut usize, too_long: u16) -> Result<Vec<u8>, End> {
        let mut searched = 0;
        loop {
            let rest = self.rest();
            let found = rest.iter().skip(searched).position(|b| *b == b'\n').map(|at| at + searched);
            searched = rest.len();
            if found.unwrap_or(searched) >= *max {
                return Err(End::Status(too_long));
            }
            if let Some(end) = found {
                let line = rest.get(..end).unwrap_or_default();
                let line = line.strip_suffix(b"\r").unwrap_or(line).to_vec();
                self.read += end + 1;
                *max -= end + 1;
                return Ok(line);
            }
            self.more(limit)?;
        }
    }

    fn head(&mut self) -> Result<Head, End> {
        let limit = Limit::Time(Instant::now() + HEAD_TIME);
        // Who sends nothing gets no answer.
        if self.rest().is_empty() {
            self.more(limit).map_err(|_| End::Close)?;
        }
        let mut first = self.line(limit, &mut { MAX_LINE }, 414)?;
        if first.is_empty() {
            first = self.line(limit, &mut { MAX_LINE }, 414)?; // Some old clients send an empty line in between.
        }
        let Ok(first) = String::from_utf8(first) else { return Err(End::Status(400)) };
        let mut words = first.split(' ');
        let (Some(method), Some(target), Some(version), None) = (words.next(), words.next(), words.next(), words.next()) else { return Err(End::Status(400)) };
        let old = match version {
            "HTTP/1.1" => false,
            "HTTP/1.0" => true,
            _ if version.starts_with("HTTP/") => return Err(End::Status(505)),
            _ => return Err(End::Status(400)),
        };
        if method.is_empty() || !method.bytes().all(is_token) || target.is_empty() {
            return Err(End::Status(400));
        }

        let (mut hosts, mut length, mut chunked, mut expects, mut stays) = (0, None, false, false, !old);
        let mut left = MAX_HEAD;
        for count in 0.. {
            let line = self.line(limit, &mut left, 431)?;
            if line.is_empty() {
                break;
            }
            if count >= MAX_HEADERS {
                return Err(End::Status(431));
            }
            let Some(colon) = line.iter().position(|b| *b == b':') else { return Err(End::Status(400)) };
            let (name, value) = line.split_at(colon);
            let value = value.get(1..).unwrap_or_default().trim_ascii();
            if name.is_empty() || !name.iter().copied().all(is_token) || value.iter().any(|b| matches!(b, 0 | b'\r')) {
                return Err(End::Status(400));
            }
            let has = |word: &str| value.split(|b| *b == b',').any(|v| v.trim_ascii().eq_ignore_ascii_case(word.as_bytes()));
            // Only a browser says that. A website could otherwise make the app warn of a computer that is none.
            if name.eq_ignore_ascii_case(b"origin") {
                return Err(End::Status(403));
            }
            if name.eq_ignore_ascii_case(b"host") {
                hosts += 1;
            } else if name.eq_ignore_ascii_case(b"content-length") {
                // Two lengths, or a strange one, would mean that we and someone in between see different requests.
                let number = std::str::from_utf8(value).ok().filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
                let Some(number) = number.and_then(|v| v.parse::<i64>().ok()) else { return Err(End::Status(400)) };
                if length.replace(number).is_some() {
                    return Err(End::Status(400));
                }
            } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
                if chunked || !value.eq_ignore_ascii_case(b"chunked") {
                    return Err(End::Status(400));
                }
                chunked = true;
            } else if name.eq_ignore_ascii_case(b"expect") {
                expects = has("100-continue");
            } else if name.eq_ignore_ascii_case(b"connection") {
                stays = !has("close") && (!old || has("keep-alive"));
            }
        }
        if hosts > 1 || (hosts == 0 && !old) {
            return Err(End::Status(400));
        }
        let asks_for_tips = target.ends_with(envelope::REPORT_PATH_TIPS);
        let Some(target) = find_target(target) else { return Err(End::Status(404)) };
        if method != "POST" {
            return Err(End::Status(405));
        }
        let length = match length {
            // A chunked body has its own length. Nothing behind it can be trusted if there are both.
            _ if chunked => {
                stays &= length.is_none();
                Length::Chunked
            }
            Some(length) => Length::Known(usize::try_from(length).ok().filter(|l| *l <= envelope::MAX_BYTES).ok_or(End::Status(413))?),
            None if old => return Err(End::Status(400)),
            None => Length::Known(0),
        };
        Ok(Head { target, asks_for_tips, length, expects: expects && !old, stays, old })
    }

    fn body(&mut self, head: &Head) -> Result<Vec<u8>, End> {
        if head.expects && self.rest().is_empty() {
            (&mut &*self.stream).write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let start = Instant::now();
        // Grows with what comes, not with what they promise.
        let mut body = Vec::new();
        match head.length {
            Length::Known(length) => self.take(length, &mut body, start)?,
            Length::Chunked => {
                // The lines in between also count, or they could go on forever.
                let mut spare = MAX_HEAD;
                loop {
                    let limit = Limit::Rate { start, received: body.len() };
                    let line = self.line(limit, &mut spare, 400)?;
                    let digits = line.split(|b| *b == b';').next().unwrap_or_default().trim_ascii();
                    let size = std::str::from_utf8(digits).ok().filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_hexdigit()));
                    let Some(size) = size.and_then(|d| usize::from_str_radix(d, 16).ok()) else { return Err(End::Status(400)) };
                    if size > envelope::MAX_BYTES.saturating_sub(body.len()) {
                        return Err(End::Status(413));
                    }
                    if size == 0 {
                        while !self.line(limit, &mut spare, 431)?.is_empty() {}
                        break;
                    }
                    self.take(size, &mut body, start)?;
                    if !self.line(Limit::Rate { start, received: body.len() }, &mut spare, 400)?.is_empty() {
                        return Err(End::Status(400));
                    }
                }
            }
        }
        Ok(body)
    }

    fn take(&mut self, mut count: usize, body: &mut Vec<u8>, start: Instant) -> Result<(), End> {
        while count > 0 {
            if self.rest().is_empty() {
                self.more(Limit::Rate { start, received: body.len() })?;
            }
            let part = self.rest();
            let part = part.get(..count.min(part.len())).unwrap_or_default();
            body.extend_from_slice(part);
            let length = part.len();
            self.read += length;
            count -= length;
        }
        Ok(())
    }

    fn answer(&self, status: u16, content: Option<&[u8]>, stays: bool, old: bool) -> io::Result<()> {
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
            410 => "Gone",
            413 => "Payload Too Large",
            414 => "URI Too Long",
            431 => "Request Header Fields Too Large",
            503 => "Service Unavailable",
            _ => "HTTP Version Not Supported",
        };
        let mut text = format!("HTTP/1.1 {status} {reason}\r\n");
        if status != 204 {
            text += &format!("Content-Length: {}\r\n", content.map_or(0, <[u8]>::len));
        }
        if content.is_some() {
            text += "Content-Type: application/octet-stream\r\n";
        }
        if status == 405 {
            text += "Allow: POST\r\n";
        }
        match (stays, old) {
            (false, _) => text += "Connection: close\r\n",
            (true, true) => text += "Connection: keep-alive\r\n",
            (true, false) => {}
        }
        text += "\r\n";
        let mut bytes = text.into_bytes();
        bytes.extend_from_slice(content.unwrap_or_default());
        (&mut &*self.stream).write_all(&bytes)
    }

    /// Hanging up while they still send would destroy our answer before they have read it. So listen a little longer.
    fn linger(&self) {
        let _ = self.stream.shutdown(Shutdown::Write);
        let limit = Limit::Time(Instant::now() + LONG);
        let mut part = [0_u8; 4096];
        for _ in 0..2048 {
            if self.receive(&mut part, limit).is_err() {
                return;
            }
        }
    }
}

/// What may be in a method or in the name of a header.
fn is_token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// Any case, a slash at the end, a query and a full address are fine.
fn find_target(target: &str) -> Option<Target> {
    let path = match target.split_once("://") {
        Some((_, rest)) if !target.starts_with('/') => rest.get(rest.find('/')?..)?,
        _ => target,
    };
    let path = path.split('?').next()?;
    let path = path.strip_suffix('/').unwrap_or(path);
    if path.eq_ignore_ascii_case(envelope::REPORT_PATH) {
        Some(Target::Report)
    } else if path.eq_ignore_ascii_case(Ask::PATH) {
        Some(Target::Ask)
    } else if path.eq_ignore_ascii_case(Prompt::PATH) {
        Some(Target::Prompt)
    } else {
        None
    }
}
