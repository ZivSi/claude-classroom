//! The web server, as browsers, hooks and attackers see it.

use super::{for_the_setup, page};
use super::room::Room;
use super::server::Server;
use super::settings::Settings;
use crate::testing::TempDir;
use classroom_core::room_state::RoomState;
use classroom_core::{envelope, time, SessionReport, SessionStatus};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    room: Arc<Room>,
    server: Option<Server>,
    settings: Settings,
    port: u16,
    _temp: TempDir,
}

impl Rig {
    fn new() -> Rig {
        Rig::with(|_| {})
    }

    fn with(change: impl FnOnce(&mut Room)) -> Rig {
        let temp = TempDir::new();
        std::fs::create_dir(temp.path("plugin")).unwrap();
        let mut room = Room::load(Path::new(&temp.path("")), Default::default());
        change(&mut room);
        let room = Arc::new(room);
        let settings = Settings::new(0);
        let server = Server::start(room.clone(), &settings).unwrap();
        Rig { port: server.port(), room, server: Some(server), settings, _temp: temp }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        stream
    }

    /// The whole answer to raw bytes.
    fn raw(&self, request: &[u8]) -> String {
        let mut stream = self.connect();
        let _ = stream.write_all(request);
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer).into_owned()
    }

    fn status(&self, request: &[u8]) -> u16 {
        self.raw(request).split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
    }

    /// `more` are lines of the head.
    fn get(&self, target: &str, more: &str) -> u16 {
        self.status(format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{more}\r\n", self.port).as_bytes())
    }

    fn post(&self, target: &str, more: &str, body: &[u8]) -> u16 {
        let mut request = format!("POST {target} HTTP/1.1\r\nHost: localhost:{}\r\nContent-Length: {}\r\n{more}\r\n", self.port, body.len()).into_bytes();
        request.extend_from_slice(body);
        self.status(&request)
    }

    fn key(&self) -> String {
        format!("X-Classroom-Key: {}\r\n", self.settings.secret)
    }

    fn report(&self, id: &str) -> u16 {
        let report = SessionReport { sent_at: time::now(), session_id: id.into(), status: Some(SessionStatus::Finished), ..Default::default() };
        self.post("/report", "", &envelope::seal(&report, &envelope::parse_key(&self.settings.key).unwrap()))
    }
}

#[test]
fn only_the_secret_opens_the_page() {
    let rig = Rig::new();
    let (secret, port) = (&rig.settings.secret, rig.port);
    let page = rig.raw(format!("GET /?k={secret} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes());
    assert!(page.starts_with("HTTP/1.1 200 ") && page.contains(&format!("Set-Cookie: classroom={secret}; Path=/; HttpOnly; SameSite=Strict\r\n")), "{page}");
    assert!(page.contains(&format!("Content-Security-Policy: {}\r\n", page::POLICY)) && page.contains("Referrer-Policy: no-referrer\r\n"));
    let good = [
        format!("Cookie: a=b; classroom={secret}\r\n"),
        format!("Cookie: a=b\r\nCookie: classroom={secret}\r\n"),
        rig.key(),
        format!("Origin: http://localhost:{port}\r\n{}", rig.key()),
    ];
    for more in &good {
        assert_eq!(200, rig.get("/", more), "{more}");
    }
    assert!(!rig.raw(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}\r\n", rig.key()).as_bytes()).contains("Set-Cookie"));
    let wrong = "0".repeat(64);
    assert_eq!([204, 204], ["/asks?key=a", "/asks"].map(|path| rig.get(path, &rig.key())), "nobody knows that session");
    assert_eq!([200, 200, 400, 200], ["/state", "/work?hours=4", "/work", "/cheer"].map(|path| rig.get(path, &rig.key())));
    for (target, more) in [("/state", String::new()), ("/work?hours=4", String::new()), ("/cheer", String::new()), ("/asks?key=a", String::new()),
        ("/", String::new()), ("/?k=", String::new()), ("/x", String::new()), ("/", format!("Referer: http://127.0.0.1:{port}/?k={secret}\r\n")),
        ("/events", format!("Cookie: classroom={wrong}\r\n"))] {
        assert_eq!(401, rig.get(target, &more), "{target} {more}");
    }
    assert_eq!(401, rig.get(&format!("/?k={wrong}"), ""));
    assert_eq!(401, rig.get(&format!("/?k={}", &secret[..63]), ""));
    // A link or a form of another page can carry an address, but not do anything.
    assert_eq!(401, rig.post(&format!("/do?k={secret}"), "", br#"{"act":"dismiss","key":"a"}"#));
}

/// A hook that hears 202 does not look for a watcher, so it must be true.
#[test]
fn only_who_watches_the_same_sessions_and_stays_says_so() {
    let rig = Rig::new();
    let seal = |id: &str| {
        let report = SessionReport { sent_at: time::now(), session_id: id.into(), status: Some(SessionStatus::Working), ..Default::default() };
        envelope::seal(&report, &envelope::parse_key(&rig.settings.key).unwrap())
    };
    let tell = |query: &str| rig.post(&format!("/report{query}"), "", &seal("a"));
    assert_eq!([204; 3], ["?folder=pc1", "?folder=", "?tips"].map(tell), "nobody watches yet");
    rig.room.watch("pc1");
    assert_eq!([202, 204, 204, 204], ["?folder=pc1", "?folder=pc2", "?tips", ""].map(tell));
    assert!(!rig.room.leave(), "somebody relies on it");
    assert_eq!(202, tell("?folder=pc1"));
    assert!(rig.room.wait_for_nudge(Duration::from_secs(5), true));
    assert!(rig.room.leave());
    assert_eq!(204, tell("?folder=pc1"));
}

#[test]
fn foreign_pages_and_names_are_refused_even_with_the_secret() {
    let rig = Rig::new();
    let (key, port) = (rig.key(), rig.port);
    let hosts = ["evil.example", "127.0.0.1", "127.0.0.1:1", "localhost.evil:1", "", "[::1]:1"].map(str::to_owned);
    for host in hosts.into_iter().chain([format!("evil.example:{port}"), format!("127.0.0.1:{port}.evil"), format!("x@127.0.0.1:{port}")]) {
        assert_eq!(403, rig.status(format!("GET / HTTP/1.1\r\nHost: {host}\r\n{key}\r\n").as_bytes()), "{host}");
    }
    let origins = ["null", "http://evil.example", "http://127.0.0.1:3000", "t3code://app"].map(str::to_owned);
    for origin in origins.into_iter().chain([format!("https://127.0.0.1:{port}"), format!("http://127.0.0.1:{port}.evil")]) {
        assert_eq!(403, rig.get("/events", &format!("Origin: {origin}\r\n{key}")), "{origin}");
        assert_eq!(403, rig.post("/do", &format!("Origin: {origin}\r\n{key}"), b"{}"), "{origin}");
    }
}

#[test]
fn strange_requests_are_refused() {
    let rig = Rig::new();
    let (key, port) = (rig.key(), rig.port);
    for target in ["/../settings.json", "/..%2f..%2fsettings.json", "//", "/%00", "/plugin/settings.json", "/C:/Windows/win.ini", "/do"] {
        assert_eq!(404, rig.get(target, &key), "{target}");
    }
    let host = format!("Host: 127.0.0.1:{port}\r\n{key}");
    let cases: Vec<(u16, Vec<u8>)> = vec![
        (400, b"\xff\xfe\xfd\r\n\r\n".to_vec()),
        (400, [b"GET /\xc3\x28 HTTP/1.1\r\n", host.as_bytes(), b"\r\n"].concat()),
        (200, [b"GET / HTTP/1.1\r\nX-Other: \xff\xff\r\n", host.as_bytes(), b"\r\n"].concat()),
        (400, format!("GET / HTTP/1.1\r\n{host}Host: 127.0.0.1:{port}\r\n\r\n").into()),
        (400, format!("GET / HTTP/1.1\r\n{key}\r\n").into()),
        (400, format!("GET / HTTP/2\r\n{host}\r\n").into()),
        (400, format!("GET / HTTP/1.1\r\n folded: x\r\n{host}\r\n").into()),
        (400, format!("GET / HTTP/1.1\r\n{host}no colon\r\n\r\n").into()),
        (400, format!("GET http://127.0.0.1:{port}/ HTTP/1.1\r\n{host}\r\n").into()),
        (405, format!("DELETE / HTTP/1.1\r\n{host}\r\n").into()),
        (411, format!("POST /do HTTP/1.1\r\n{host}Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n").into()),
        (400, format!("POST /do HTTP/1.1\r\n{host}Content-Length: -1\r\n\r\n").into()),
        (400, format!("POST /do HTTP/1.1\r\n{host}Content-Length: 1\r\nContent-Length: 2\r\n\r\nab").into()),
        (413, format!("POST /do HTTP/1.1\r\n{host}Content-Length: 200000\r\n\r\n").into()),
        (413, format!("POST /report HTTP/1.1\r\n{host}Content-Length: 99999999999999999999999\r\n\r\n").into()),
        (431, format!("GET / HTTP/1.1\r\n{host}X: {}\r\n\r\n", "x".repeat(40_000)).into()),
        (404, format!("POST /other HTTP/1.1\r\n{host}\r\n").into()),
    ];
    for (expected, request) in cases {
        assert_eq!(expected, rig.status(&request), "{}", String::from_utf8_lossy(&request[..request.len().min(100)]));
    }
    for body in [&b"\xff\xfe"[..], b"", b"[]", br#"{"act":"other"}"#, br#"{"act":"rename","key":1}"#, "[".repeat(4000).as_bytes()] {
        assert_eq!(400, rig.post("/do", &key, body));
    }
    assert_eq!(401, rig.post("/report", &key, b"not sealed"));
}

#[test]
fn an_open_page_hears_of_every_change() {
    let rig = Rig::new();
    let mut stream = rig.connect();
    stream.write_all(format!("GET /events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}\r\n", rig.port, rig.key()).as_bytes()).unwrap();
    let mut lines = BufReader::new(stream).lines().map_while(Result::ok);
    assert_eq!("HTTP/1.1 200 OK", lines.next().unwrap());
    assert!(lines.any(|l| l == "event: page"), "the version of the page comes first");
    assert_eq!(format!("data: {:x}", super::page::version()), lines.next().unwrap());
    // The first one is empty: there is no trouble.
    let mut next = || -> RoomState {
        let state = lines.find(|l| l.starts_with("data: {")).unwrap();
        serde_json::from_str(state.trim_start_matches("data: ")).unwrap()
    };
    assert!(next().tables.is_empty(), "at once");
    assert_eq!(204, rig.report("a"));
    assert_eq!(1, next().tables.len());
    assert_eq!(204, rig.post("/do", &rig.key(), r#"{"act":"rename","key":"a","name":"Zoë"}"#.as_bytes()));
    assert_eq!("Zoë", next().names["a"]);
    assert_eq!(204, rig.post("/do", &rig.key(), br#"{"act":"dismiss","key":"a"}"#));
    assert_eq!(1, next().sofa.len());
    assert_eq!(1, rig.room.viewers());
    drop(lines);
    let start = Instant::now();
    while rig.room.viewers() > 0 {
        assert!(start.elapsed() < Duration::from_secs(10), "a closed page is noticed");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn silent_connections_keep_nobody_out() {
    let mut rig = Rig::new();
    let _silent: Vec<TcpStream> = (0..200).map(|_| rig.connect()).collect();
    // These have the key, but never send the body that they promise.
    let mut slow: Vec<TcpStream> = (0..20).map(|_| rig.connect()).collect();
    for stream in &mut slow {
        let _ = stream.write_all(format!("POST /do HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}Content-Length: 9\r\n\r\n", rig.port, rig.key()).as_bytes());
    }
    let start = Instant::now();
    assert_eq!(200, rig.get("/", &rig.key()));
    assert_eq!(204, rig.report("a"));
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    // Afterwards the port is free, also with all of them still there.
    drop(rig.server.take());
    let again = Settings { port: rig.port, ..rig.settings.clone() };
    drop(Server::start(Arc::new(Room::load(Path::new(&rig._temp.path("")), Default::default())), &again).unwrap());
}

#[test]
fn documents_need_the_secret_and_a_session() {
    let rig = Rig::new();
    let key = rig.key();
    assert_eq!(401, rig.get("/doc?key=a&n=0", ""));
    for (target, status) in [("/doc", 400), ("/doc?key=a&n=-1", 400), ("/doc?key=a&n=99999999999999999999999", 400), ("/doc?key=a&n=0", 404), ("/doc?key=%2Fetc%2Fpasswd&n=0", 404), ("/doc?key=%zz%ff%&n=0", 404)] {
        assert_eq!(status, rig.get(target, &key), "{target}");
    }
}

#[test]
fn a_page_that_comes_back_hears_that_a_problem_is_over() {
    let rig = Rig::new();
    let first = || {
        let mut stream = rig.connect();
        stream.write_all(format!("GET /events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}\r\n", rig.port, rig.key()).as_bytes()).unwrap();
        let lines = BufReader::new(stream).lines().map_while(Result::ok);
        lines.skip_while(|l| l != "event: trouble").take(2).collect::<Vec<_>>()
    };
    rig.room.set_trouble(("Lost".into(), true));
    assert_eq!("data: Lost", first()[1]);
    // As from a helper that has just started: it does not know what the one before it said.
    rig.room.set_trouble((String::new(), false));
    assert_eq!("data: ", first()[1]);
    // Whoever opens the page in a browser reads why it is not in T3 Code.
    rig.room.set_missing(Some("It refused."));
    assert_eq!("data: It is not in the list of T3 Code. It refused.", first()[1]);
    rig.room.set_missing(None);
    assert_eq!("data: ", first()[1]);
}

#[test]
fn the_teacher_has_a_measured_tip_at_once_and_then_those_of_a_claude() {
    use crate::guide::{Problem, Way};
    let way: Way = |_, text, job, _| {
        if job.model != "sonnet" || !text.contains("was told") || !text.contains("\"fix it\"") {
            return Err(Problem::SignedOut);
        }
        Ok(r#"[{"turn":1,"title":"Name the file","seen":"You said only: fix it.","do":"Say which file it is about.","say":"Fix the total in cart.ts."}]"#.into())
    };
    let rig = Rig::with(|room| room.guide.ways = vec![way]);
    let post = |path: &str| rig.raw(format!("POST {path} HTTP/1.1\r\nHost: localhost:{}\r\n{}Content-Length: 0\r\n\r\n", rig.port, rig.key()).as_bytes());
    assert!(post("/tip").starts_with("HTTP/1.1 204 ") && post("/learn").ends_with("\r\n\r\n0"), "nothing has happened yet");
    rig.room.apply(&classroom_core::SessionReport { session_id: "a".into(), sent_at: classroom_core::time::now(), task: Some("fix it".into()),
        status: Some(classroom_core::SessionStatus::Working), ..Default::default() });
    rig.room.note_time(false).unwrap();
    assert!(post("/learn").ends_with("\r\n\r\n1") && post("/learn").ends_with("\r\n\r\n1"), "what waits is not asked for again");
    let tip = post("/tip");
    assert!(tip.starts_with("HTTP/1.1 200 ") && tip.contains("\"say\":\"Fix the total in cart.ts.\""), "{tip}");
    assert!(post("/tip").starts_with("HTTP/1.1 204 ") && post("/learn").ends_with("\r\n\r\n0"), "the same one does not come twice");
    assert_eq!([404, 404], ["/tip", "/learn"].map(|path| rig.get(path, &rig.key())));
    assert_eq!([401, 401], ["/tip", "/learn"].map(|path| rig.post(path, "", b"")));
}

#[test]
fn a_question_about_the_program_is_answered_and_nobody_answers_for_a_closed_page() {
    use crate::guide::{Problem, Way};
    use std::sync::atomic::{AtomicBool, Ordering};
    static HAS_LEFT: AtomicBool = AtomicBool::new(false);
    let way: Way = |_, text, _, is_wanted| {
        if text.ends_with("Question: wait\n") {
            while is_wanted() {
                std::thread::sleep(Duration::from_millis(20));
            }
            HAS_LEFT.store(true, Ordering::Relaxed);
            return Err(Problem::Left);
        }
        if text.ends_with("Question: no\n") { Err(Problem::SignedOut) } else { Ok("The **sofa** \u{e9}".into()) }
    };
    let rig = Rig::with(|room| room.guide.ways = vec![way]);
    let ask = |body: &str, more: &str| format!("POST /ask HTTP/1.1\r\nHost: localhost:{}\r\n{more}Content-Length: {}\r\n\r\n{body}", rig.port, body.len());
    let good = rig.raw(ask(r#"{"question":"What?","before":[{"q":"a","a":"b"}]}"#, &rig.key()).as_bytes());
    assert!(good.starts_with("HTTP/1.1 200 ") && good.ends_with("\r\n\r\nThe **sofa** \u{e9}"), "{good}");
    let bad = rig.raw(ask(r#"{"question":"no"}"#, &rig.key()).as_bytes());
    assert!(bad.starts_with("HTTP/1.1 503 ") && bad.contains("signed out"), "{bad}");
    // The same guard as for everything else.
    assert_eq!(401, rig.status(ask(r#"{"question":"What?"}"#, "").as_bytes()));
    assert_eq!(403, rig.status(ask(r#"{"question":"What?"}"#, &format!("Origin: http://evil.example\r\n{}", rig.key())).as_bytes()));
    assert_eq!(404, rig.get("/ask", &rig.key()));
    assert_eq!([400, 400], ["{}", "x"].map(|body| rig.post("/ask", &rig.key(), body.as_bytes())));
    let mut page = rig.connect();
    page.write_all(ask(r#"{"question":"wait"}"#, &rig.key()).as_bytes()).unwrap();
    let start = Instant::now();
    while !rig.raw(ask(r#"{"question":"What?"}"#, &rig.key()).as_bytes()).contains("another question") {
        assert!(start.elapsed() < Duration::from_secs(5), "one at a time");
    }
    drop(page);
    while !HAS_LEFT.load(Ordering::Relaxed) {
        assert!(start.elapsed() < Duration::from_secs(10), "a closed page needs no answer");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_setup_shows_the_reason_in_one_line() {
    let shown = |problem: &str| String::from_utf16(&for_the_setup(problem).chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()).unwrap();
    let problem = "T3 Code refused.\nIt is tried again. Until then, click \"Classroom\", or open the page above in a browser. (T3 Code 0.1.0)";
    assert_eq!("T3 Code refused. It is tried again. (T3 Code 0.1.0)", shown(problem));
    assert_eq!("J\u{f6}rg", shown("J\u{f6}rg"));
    assert_eq!(900, shown(&"a".repeat(5000)).len());
}
