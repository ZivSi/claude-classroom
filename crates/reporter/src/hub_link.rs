//! Finds the app by its computer's name, because the address in a home network can change. Looking up a name can take longer
//! than a hook may, so the address that worked last is tried at the same time. The first one that connects is used.
//! The app is on the local network, so a system-wide web proxy is not used, and an address on the internet is never tried.

use crate::fingerprint;
use crate::files::write_file_quickly;
use classroom_core::near;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Timeout,
    Failed(String),
}

type LookUp = Arc<dyn Fn(&str, u16) -> io::Result<Vec<SocketAddr>> + Send + Sync>;

pub struct HubLink {
    host: String,
    port: u16,
    memory: PathBuf,
    look_up: LookUp,
}

enum News {
    /// The addresses of the name.
    Found(io::Result<Vec<SocketAddr>>),
    /// With its place in the order in which problems matter.
    Opened(usize, io::Result<TcpStream>),
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// Stands behind an address where somebody else, or nobody, answered the last time.
const DOUBT: &str = "?";
/// So long the name goes before such an address. The local network answers in far less.
const HEAD_START: Duration = Duration::from_millis(600);
/// So long the address that worked last goes before the name. It nearly always works, and then no question goes to the whole network at each hook.
const NAME_WAITS: Duration = Duration::from_millis(150);
/// The app's answers are far smaller.
const MAX_ANSWER: usize = 64 * 1024;
const OPEN_STACK: usize = 64 * 1024;

impl HubLink {
    /// `hub` is only for the name of the file that remembers its address.
    pub fn new(hub: &str, host: &str, port: u16, state_dir: &Path) -> Self {
        let memory = state_dir.join(format!("address-{}", fingerprint::of(hub, 4)));
        HubLink { host: host.into(), port, memory, look_up: Arc::new(look_up) }
    }

    /// The app also told its address, so the first time nobody has to find the name.
    pub fn start_with(&self, address: &str) {
        if let Some(address) = parse_address(address).filter(|a| near::is_near(a.ip()) && !a.ip().is_loopback()) {
            self.remember(address);
        }
    }

    /// Whoever is at this address now may not be the app. From now on the name comes first, but not every network answers to names.
    pub fn forget_address(&self) {
        if let Some((address, false)) = self.known() {
            let _ = write_file_quickly(&self.memory, &(address_text(address) + DOUBT), false); // The name still works.
        }
    }

    /// The address that worked last, and whether it is in doubt.
    fn known(&self) -> Option<(SocketAddr, bool)> {
        let text = std::fs::read_to_string(&self.memory).ok()?;
        let text = text.trim();
        let address = text.strip_suffix(DOUBT);
        Some((parse_address(address.unwrap_or(text))?, address.is_some()))
    }

    fn connect(&self, deadline: Instant) -> Result<TcpStream, Problem> {
        let deadline = deadline.min(Instant::now() + CONNECT_TIMEOUT);
        let failed = |why: &str| Problem::Failed(format!("{why} ({}:{})", self.host, self.port));
        // Without a name there is nothing to choose from, as for the helper on this computer.
        if let Some(address) = parse_address(&self.host) {
            let stream = connect_to(with_port(address, self.port), deadline).map_err(|e| match e.kind() {
                ErrorKind::TimedOut => Problem::Timeout,
                _ => failed(&explain(&e)),
            })?;
            let _ = stream.set_nodelay(true);
            return Ok(stream);
        }
        let (send, receive) = channel();
        let mut waiting = 0;
        let known = self.known();
        let (look_up, name, port, answer) = (self.look_up.clone(), self.host.clone(), self.port, send.clone());
        let name_waits = if matches!(known, Some((_, false))) { NAME_WAITS } else { Duration::ZERO };
        let task = move || {
            thread::sleep(name_waits);
            drop(answer.send(News::Found(look_up(&name, port))));
        };
        waiting += usize::from(thread::Builder::new().stack_size(OPEN_STACK).spawn(task).is_ok());
        if let Some((address, is_doubtful)) = known {
            let wait = if is_doubtful { HEAD_START } else { Duration::ZERO };
            waiting += open(with_port(address, self.port), usize::MAX - 1, wait, deadline, &send);
        }
        // What went wrong with the name itself matters most.
        let mut problem = (usize::MAX, String::from("no thread could be started"));
        let mut note = |order: usize, e: io::Error| {
            if order < problem.0 {
                problem = (order, explain(&e));
            }
        };
        let mut timed_out = false;
        while waiting > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            match receive.recv_timeout(left) {
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Err(Problem::Timeout),
                Ok(News::Found(found)) => {
                    waiting -= 1;
                    match found {
                        // A computer can have several, and some lead nowhere from here.
                        Ok(found) if !found.is_empty() => {
                            for (i, address) in found.into_iter().take(8).enumerate() {
                                waiting += open(address, i, Duration::ZERO, deadline, &send);
                            }
                        }
                        Ok(_) => note(0, ErrorKind::HostUnreachable.into()),
                        Err(e) => note(0, e),
                    }
                }
                Ok(News::Opened(order, Err(e))) => {
                    waiting -= 1;
                    timed_out |= e.kind() == ErrorKind::TimedOut;
                    note(order, e);
                }
                // The others end by themselves: nobody takes what they find.
                Ok(News::Opened(_, Ok(stream))) => {
                    if let Ok(address) = stream.peer_addr() {
                        if known != Some((without_port(address), false)) {
                            self.remember(address);
                        }
                    }
                    let _ = stream.set_nodelay(true);
                    return Ok(stream);
                }
            }
        }
        Err(if timed_out { Problem::Timeout } else { failed(&problem.1) })
    }

    fn remember(&self, address: SocketAddr) {
        if let Some(folder) = self.memory.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = write_file_quickly(&self.memory, &address_text(address), false); // The name still works.
    }

    /// Sends one message and returns the number and the content of the answer.
    pub fn post(&self, path: &str, body: &[u8], timeout: Duration) -> Result<(u16, Vec<u8>), Problem> {
        let deadline = Instant::now() + timeout;
        let stream = self.connect(deadline)?;
        exchange(&stream, &format!("{}:{}", bracketed(&self.host), self.port), path, body, deadline).map_err(|e| match e.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => {
                self.forget_address();
                Problem::Timeout
            }
            kind => {
                if kind == ErrorKind::InvalidData {
                    self.forget_address();
                }
                Problem::Failed(explain(&e))
            }
        })
    }
}

/// Asks only the local network itself, never a name server: that could be on the internet.
pub fn look_up(name: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let name = name.strip_suffix(".local").unwrap_or(&name);
    let (own, here) = (crate::process::machine_name().to_ascii_lowercase(), vec![SocketAddr::from(([127, 0, 0, 1], port))]);
    if name == "localhost" || name == own {
        return Ok(here);
    }
    let found = crate::local_name::look_up(&format!("{name}.local"), port);
    // Windows cuts its own name after 15 letters, and another PC can begin the same way.
    if found.is_empty() && own.len() == 15 && name.starts_with(&own) {
        return Ok(here);
    }
    if found.is_empty() { Err(io::Error::other("no computer in this network answers to this name")) } else { Ok(found) }
}

fn address_text(address: SocketAddr) -> String {
    match address {
        SocketAddr::V6(a) if a.scope_id() != 0 => format!("{}%{}", a.ip(), a.scope_id()),
        a => a.ip().to_string(),
    }
}

fn connect_to(address: SocketAddr, deadline: Instant) -> io::Result<TcpStream> {
    if !near::is_near(address.ip()) {
        return Err(io::Error::other(near::TOO_FAR));
    }
    TcpStream::connect_timeout(&address, deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)))
}

/// Returns how many attempts were started. Each reports back exactly once.
fn open(address: SocketAddr, order: usize, wait: Duration, deadline: Instant, send: &Sender<News>) -> usize {
    if !near::is_near(address.ip()) {
        // Computers at home often have such an address too. What is wrong with their other ones matters more.
        return usize::from(send.send(News::Opened(usize::MAX - 2, Err(io::Error::other(near::TOO_FAR)))).is_ok());
    }
    let send = send.clone();
    let task = move || {
        thread::sleep(wait);
        drop(send.send(News::Opened(order, connect_to(address, deadline))));
    };
    usize::from(thread::Builder::new().stack_size(OPEN_STACK).spawn(task).is_ok())
}

/// An address without a port has the port 0.
fn parse_address(text: &str) -> Option<SocketAddr> {
    let (address, scope) = text.split_once('%').unwrap_or((text, "0"));
    if let Ok(v6) = address.parse::<Ipv6Addr>() {
        return Some(SocketAddrV6::new(v6, 0, 0, scope.parse().unwrap_or(0)).into());
    }
    text.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, 0))
}

fn with_port(mut address: SocketAddr, port: u16) -> SocketAddr {
    address.set_port(port);
    address
}

fn without_port(address: SocketAddr) -> SocketAddr {
    match with_port(address, 0) {
        SocketAddr::V6(a) => SocketAddrV6::new(*a.ip(), 0, 0, a.scope_id()).into(),
        v4 => v4,
    }
}

fn bracketed(host: &str) -> String {
    if host.contains(':') { format!("[{}]", host.split('%').next().unwrap_or_default()) } else { host.into() }
}

/// The words of the system, without what Rust adds.
fn explain(e: &io::Error) -> String {
    let text = e.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    text.strip_prefix("failed to lookup address information: ").unwrap_or(text).trim_end().into()
}

fn exchange(mut stream: &TcpStream, host: &str, path: &str, body: &[u8], deadline: Instant) -> io::Result<(u16, Vec<u8>)> {
    let left = || Some(deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1)));
    let mut request = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
    request.extend_from_slice(body);
    stream.set_write_timeout(left())?;
    // Someone who refuses early may close before everything is sent. Its answer still counts.
    let sent = stream.write_all(&request);
    let mut answer = Vec::new();
    let mut part = [0u8; 2048];
    loop {
        if let Some(whole) = understand(&answer, false)? {
            return Ok(whole);
        }
        if Instant::now() >= deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(left())?;
        match stream.read(&mut part) {
            Ok(0) => break,
            Ok(count) => answer.extend_from_slice(&part[..count]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if answer.is_empty() || matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => return Err(e),
            Err(_) => break,
        }
        if answer.len() > MAX_ANSWER {
            return Err(io::Error::new(ErrorKind::InvalidData, "The answer is too long."));
        }
    }
    sent?;
    understand(&answer, true)?.ok_or_else(|| io::Error::new(ErrorKind::UnexpectedEof, "The connection was closed without an answer."))
}

/// Reads an HTTP answer. None if more has to come.
fn understand(answer: &[u8], is_all: bool) -> io::Result<Option<(u16, Vec<u8>)>> {
    let wrong = || io::Error::new(ErrorKind::InvalidData, "Something else than the app answered.");
    if !answer.starts_with(&b"HTTP/1."[..answer.len().min(7)]) {
        return Err(wrong());
    }
    let Some(end) = memchr::memmem::find(answer, b"\r\n\r\n") else { return Ok(None) };
    let head = String::from_utf8_lossy(&answer[..end]);
    let body = answer.get(end + 4..).unwrap_or_default();
    let mut lines = head.split("\r\n");
    let status: u16 = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|s| s.parse().ok()).ok_or_else(wrong)?;
    if status == 204 {
        return Ok(Some((status, Vec::new())));
    }
    let (mut length, mut chunked) = (None, false);
    for (name, value) in lines.filter_map(|l| l.split_once(':')) {
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse::<usize>().map_err(|_| wrong())?);
        }
        chunked |= name.eq_ignore_ascii_case("transfer-encoding") && value.to_ascii_lowercase().contains("chunked");
    }
    let whole = match length {
        _ if chunked => join_chunks(body),
        Some(length) => body.get(..length).map(<[u8]>::to_vec),
        None => is_all.then(|| body.to_vec()),
    };
    Ok(whole.map(|body| (status, body)))
}

/// None if more has to come.
fn join_chunks(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut whole = Vec::new();
    loop {
        let end = memchr::memmem::find(rest, b"\r\n")?;
        let size = std::str::from_utf8(&rest[..end]).ok()?.split(';').next()?.trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        rest = rest.get(end + 2..)?;
        if size == 0 {
            return Some(whole);
        }
        whole.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size.checked_add(2)?..)?;
    }
}

#[cfg(test)]
#[cfg_attr(target_os = "macos", allow(dead_code))] // It has only 127.0.0.1.
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::net::TcpListener;

    /// "Computers" are the addresses 127.0.0.x.
    fn reach(temp: &TempDir, port: u16, host: &str, dns: impl Fn(&str) -> Option<Vec<&'static str>> + Send + Sync + 'static) -> Result<String, Problem> {
        let mut link = HubLink::new("http://hub", host, port, Path::new(&temp.path("")));
        link.look_up = Arc::new(move |name, port| match dns(name) {
            Some(found) => Ok(found.iter().map(|a| SocketAddr::new(a.parse().unwrap(), port)).collect()),
            None => Err(io::Error::other("Name or service not known")),
        });
        link.connect(Instant::now() + Duration::from_secs(5)).map(|s| s.peer_addr().unwrap().ip().to_string())
    }

    fn app() -> (TcpListener, u16) {
        let app = TcpListener::bind("127.0.0.2:0").unwrap();
        let port = app.local_addr().unwrap().port();
        (app, port)
    }

    #[cfg(not(target_os = "macos"))] // It has only 127.0.0.1.
    #[test]
    fn finds_the_app_after_its_address_changed() {
        let (temp, (app, port)) = (TempDir::new(), app());
        assert_eq!(Ok("127.0.0.2".into()), reach(&temp, port, "MY-PC", |_| Some(vec!["127.0.0.2"])));
        drop(app);
        let _moved = TcpListener::bind(("127.0.0.3", port)).unwrap();
        assert_eq!(Ok("127.0.0.3".into()), reach(&temp, port, "MY-PC", |_| Some(vec!["127.0.0.3"])));
        assert_eq!(Ok("127.0.0.3".into()), reach(&temp, port, "MY-PC", |_| None)); // It remembers the new one.
    }

    #[cfg(not(target_os = "macos"))] // It has only 127.0.0.1.
    #[test]
    fn a_slow_or_failing_lookup_does_not_matter_once_it_worked() {
        let (temp, (_app, port)) = (TempDir::new(), app());
        reach(&temp, port, "MY-PC", |_| Some(vec!["127.0.0.2"])).unwrap();
        let start = Instant::now();
        let slow = |_: &str| {
            thread::sleep(Duration::from_secs(4));
            Some(vec!["127.0.0.2"])
        };
        assert_eq!(Ok("127.0.0.2".into()), reach(&temp, port, "MY-PC", slow));
        assert!(start.elapsed() < Duration::from_millis(2500));
        let temp = TempDir::new();
        assert_eq!(Err(Problem::Failed(format!("Name or service not known (MY-PC:{port})"))), reach(&temp, port, "MY-PC", |_| None));
    }

    /// Another device has the old address now, or a program there takes every connection and says nothing.
    #[cfg(not(target_os = "macos"))] // It has only 127.0.0.1.
    #[test]
    fn whoever_is_silent_at_the_old_address_does_not_hide_the_app() {
        let (temp, (silent, port)) = (TempDir::new(), app());
        let app = TcpListener::bind(("127.0.0.3", port)).unwrap();
        thread::spawn(move || {
            for mut stream in app.incoming().flatten() {
                let _ = stream.read(&mut [0; 512]);
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
            }
        });
        let mut link = HubLink::new("http://hub", "MY-PC", port, Path::new(&temp.path("")));
        link.look_up = Arc::new(|_, port| {
            thread::sleep(Duration::from_millis(100));
            Ok(vec![SocketAddr::from(([127, 0, 0, 3], port))])
        });
        link.remember(silent.local_addr().unwrap());
        assert_eq!(Err(Problem::Timeout), link.post("/report", b"", Duration::from_millis(400)));
        for _ in 0..2 {
            assert_eq!(Ok((204, vec![])), link.post("/report", b"", Duration::from_millis(400)));
        }
    }

    /// The app can have too much to do for a moment, and where nobody answers to names, only its address leads there.
    #[cfg(not(target_os = "macos"))] // It has only 127.0.0.1.
    #[test]
    fn a_doubtful_address_is_still_better_than_none() {
        let (temp, (_app, port)) = (TempDir::new(), app());
        reach(&temp, port, "MY-PC", |_| Some(vec!["127.0.0.2"])).unwrap();
        HubLink::new("http://hub", "MY-PC", port, Path::new(&temp.path(""))).forget_address();
        assert_eq!(Ok("127.0.0.2".into()), reach(&temp, port, "MY-PC", |_| None));
    }

    #[cfg(not(target_os = "macos"))] // It has only 127.0.0.1.
    #[test]
    fn skips_dead_addresses_and_knows_its_own_name() {
        let (temp, (_app, port)) = (TempDir::new(), app());
        assert_eq!(Ok("127.0.0.2".into()), reach(&temp, port, "MY-PC", |_| Some(vec!["127.0.0.9", "127.0.0.2"])));
        let own = crate::process::machine_name();
        for name in ["localhost", &own, &format!("{own}.LOCAL")] {
            assert_eq!(vec![SocketAddr::from(([127, 0, 0, 1], port))], look_up(name, port).unwrap(), "{name}");
        }
    }

    #[cfg(not(target_os = "macos"))] // It has only 127.0.0.1.
    #[test]
    fn a_plain_address_still_works() {
        let (temp, (_app, port)) = (TempDir::new(), app());
        assert_eq!(Ok("127.0.0.2".into()), reach(&temp, port, "127.0.0.2", |_| None));
        assert!(std::fs::read_dir(temp.path("")).unwrap().next().is_none());
    }

    /// Nothing is sent to it, so it fails at once.
    #[test]
    fn an_address_on_the_internet_is_never_tried() {
        let start = Instant::now();
        for (host, dns) in [("8.8.8.8", None), ("2001:db8::1", None), ("PC", Some(vec!["8.8.8.8", "2001:db8::1"]))] {
            let temp = TempDir::new();
            let Err(Problem::Failed(why)) = reach(&temp, 9, host, move |_| dns.clone()) else { panic!("{host}") };
            assert!(why.starts_with(near::TOO_FAR), "{why}");
        }
        // Also not one that an earlier version remembered.
        let temp = TempDir::new();
        HubLink::new("http://hub", "PC", 9, Path::new(&temp.path(""))).remember("8.8.8.8:9".parse().unwrap());
        assert!(reach(&temp, 9, "PC", |_| None).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn the_first_connection_needs_no_name() {
        let (temp, (_app, port)) = (TempDir::new(), app());
        let link = HubLink::new("http://hub", "MY-PC", port, Path::new(&temp.path("")));
        link.remember("127.0.0.2:1".parse().unwrap());
        for useless in ["8.8.8.8", "127.0.0.1", "x", ""] {
            link.start_with(useless);
        }
        assert_eq!(Ok("127.0.0.2".into()), reach(&temp, port, "MY-PC", |_| None));
        link.start_with("192.168.1.5");
        assert_eq!("192.168.1.5", std::fs::read_to_string(&link.memory).unwrap());
    }

    #[test]
    fn addresses_are_remembered_as_text() {
        for text in ["192.168.1.5", "fe80::1%4", "::1"] {
            let temp = TempDir::new();
            let link = HubLink::new("h", "pc", 1, Path::new(&temp.path("")));
            link.remember(with_port(parse_address(text).unwrap(), 5));
            assert_eq!(text, std::fs::read_to_string(&link.memory).unwrap());
        }
        assert_eq!(None, parse_address("my-pc"));
    }

    #[test]
    fn answers_are_understood() {
        let read = |text: &str, all| understand(text.as_bytes(), all).map_err(|e| e.kind());
        assert_eq!(Ok(None), read("", false));
        assert_eq!(Ok(None), read("HTTP/1.1 204 No Content\r\n", false));
        assert_eq!(Ok(Some((204, vec![]))), read("HTTP/1.1 204 No Content\r\n\r\n", false));
        assert_eq!(Ok(None), read("HTTP/1.1 200 OK\r\ncontent-length: 3\r\n\r\nab", false));
        assert_eq!(Ok(Some((200, b"abc".to_vec()))), read("HTTP/1.1 200 OK\r\ncontent-length: 3\r\n\r\nabc", false));
        assert_eq!(Ok(Some((200, b"abcd".to_vec()))), read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n1\r\nd\r\n0\r\n\r\n", false));
        assert_eq!(Ok(None), read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nabc", true));
        assert_eq!(Ok(Some((401, vec![]))), read("HTTP/1.1 401 Unauthorized\r\n\r\n", true));
        assert_eq!(Err(ErrorKind::InvalidData), read("SSH-2.0-x", false));
        assert_eq!(Err(ErrorKind::InvalidData), read("HTTP/1.1 x\r\n\r\n", false));
    }

    #[test]
    fn posts_and_gives_up_in_time() {
        let app = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = app.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = app.accept().unwrap();
            let mut got = Vec::new();
            let mut part = [0; 512];
            while !got.ends_with(b"hello") {
                let count = stream.read(&mut part).unwrap();
                got.extend_from_slice(&part[..count]);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
            let silent = app.accept().unwrap();
            thread::sleep(Duration::from_millis(600));
            drop(silent);
            String::from_utf8(got).unwrap()
        });
        let temp = TempDir::new();
        let link = HubLink::new("h", "127.0.0.1", port, Path::new(&temp.path("")));
        assert_eq!(Ok((200, b"ok".to_vec())), link.post("/report", b"hello", Duration::from_secs(5)));
        assert_eq!(Err(Problem::Timeout), link.post("/report", b"hello", Duration::from_millis(200)));
        assert!(server.join().unwrap().starts_with(&format!("POST /report HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 5\r\n")));
        assert!(matches!(link.post("/report", b"", Duration::from_secs(3)), Err(Problem::Failed(_))));
    }
}
