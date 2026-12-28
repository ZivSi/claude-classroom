use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use classroom_core::{envelope, time, Ask, AskDesk, Clock, SessionReport, SessionStatus, SessionStore, StepState, SystemClock, Timeline, HOUR, MINUTE, SECOND, Outcome, Progress, Prompt, PromptDesk, Ready};

use super::app_settings::AppSettings;
use super::hub_server::HubServer;
use super::persistence::read_sessions;
use super::{demo_data, local_doc, net};

const KEY: &str = "abababababababababababababababababababababababababababababababab";

/// An empty folder that goes away afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!("classroom-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn load(&self, text: impl AsRef<[u8]>) -> AppSettings {
        fs::write(self.0.join("settings.json"), text).unwrap();
        AppSettings::load_from(self.0.clone())
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Settings

#[cfg(unix)]
#[test]
fn nobody_else_on_this_computer_reads_the_pairing_key() {
    let folder = Folder::new();
    assert_eq!(64, AppSettings::load_from(folder.0.clone()).key.len());
    let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(folder.0.join("settings.json")).unwrap().permissions());
    assert_eq!(0o600, mode & 0o777);
}

#[test]
fn settings_of_the_first_version_are_kept() {
    let folder = Folder::new();
    let text = format!("{{\r\n  \"Key\": \"{KEY}\",\r\n  \"Port\": 48000,\r\n  \"Theme\": \"Ninjas\",\r\n  \"GhostMinutes\": 0,\r\n  \"Evenings\": false,\r\n  \"NotifyNeedsYou\": false,\r\n  \"NotifyFinished\": true,\r\n  \"Monitoring\": true,\r\n  \"Productive\": true\r\n}}");
    let s = folder.load(&text);
    assert_eq!((s.key.as_str(), s.port, s.theme.as_str(), s.ghost_minutes, s.evenings, s.notify_needs_you, s.notify_finished, s.monitoring), (KEY, 48000, "Ninjas", 0, false, false, true, true));
    assert_eq!(s.problem(), "");
    assert_eq!(folder.text("settings.json"), text, "reading changes nothing");
    s.save();
    // "Productive" was a switch of its own once.
    assert_eq!(folder.text("settings.json"), text.replace("\r\n", "\n").replace("\"Productive\": true", "\"Suggestions\": true,\n  \"KnowsSofa\": false"));
    assert!(!folder.0.join("settings.json.tmp").exists());
}

#[test]
fn one_wrong_value_does_not_cost_the_pairing_key() {
    let folder = Folder::new();
    let same = [
        format!(r#"{{"Key":"{KEY}","Port":"x","Theme":5,"GhostMinutes":1.5,"Evenings":null,"NotifyFinished":"yes","Monitoring":3,"OpenInT3":true}}"#),
        format!(r#"{{"Port":99999999999999,"More":{{"a":[1,"}}]",{{}}]}},"Key":"{KEY}","Theme":"\ud800"}}"#),
        format!(r#"{{"Port":1e999,"GhostMinutes":tru,"Key":"{KEY}",}}"#),
        format!("\u{feff}// mine\n{{ /* }} */ \"Key\" /**/ : \"{KEY}\" // , \n , \"Port\": 0 }} // end"),
        format!(r#"{{"Key":"nonsense","\u004bey":"{KEY}"}}"#),
    ];
    for text in same {
        let s = folder.load(&text);
        assert_eq!((s.key.as_str(), s.port, s.theme.as_str(), s.ghost_minutes, s.evenings, s.notify_finished, s.monitoring, s.problem()), (KEY, 47800, "", 10, true, true, false, ""), "{text}");
    }
    let wide: Vec<u8> = "\u{feff}".encode_utf16().chain(format!(r#"{{"Key":"{KEY}"}}"#).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    assert_eq!(folder.load(wide).key, KEY);
    assert_eq!(folder.load(format!(r#"{{"Key":"{KEY}","Theme":"Minions","GhostMinutes":-5}}"#)).theme, "Pips");
    assert!(!folder.0.join("settings.json.damaged").exists());
}

#[test]
fn a_damaged_file_is_kept_and_reported() {
    for damaged in [format!(r#"{{"Key":"{KEY}","Port"#), String::new(), "[]".into(), r#"{"Key":"short"}"#.into(), "{\"Key\":\"".into(), "{/*".into(), "{\"a\":}".into(), "\0\0\0".into()] {
        let folder = Folder::new();
        let s = folder.load(&damaged);
        assert!(s.problem().contains("new pairing key"), "{damaged}");
        assert_eq!(folder.text("settings.json.damaged"), damaged);
        assert!(s.key != KEY && envelope::parse_key(&s.key).is_ok());
        let again = AppSettings::load_from(folder.0.clone());
        assert_eq!((again.key.as_str(), again.problem()), (s.key.as_str(), ""));
    }
}

#[test]
fn the_first_start_makes_a_key() {
    let folder = Folder::new();
    let s = AppSettings::load_from(folder.0.join("new"));
    assert_eq!(s.problem(), "");
    assert_eq!(AppSettings::load_from(folder.0.join("new")).key, s.key);
}

#[test]
fn a_new_key_that_cannot_be_saved_is_reported() {
    let folder = Folder::new();
    // The draft cannot be written where a folder is.
    fs::create_dir(folder.0.join("settings.json.tmp")).unwrap();
    let s = AppSettings::load_from(folder.0.clone());
    assert!(envelope::parse_key(&s.key).is_ok());
    assert!(s.problem().contains("could not be saved"), "{}", s.problem());
}

#[test]
fn a_settings_file_that_cannot_be_read_is_never_replaced() {
    let folder = Folder::new();
    fs::create_dir(folder.0.join("settings.json")).unwrap();
    let s = AppSettings::load_from(folder.0.clone());
    assert!(s.problem().contains("locked"));
    s.save();
    assert!(folder.0.join("settings.json").is_dir());
}

#[test]
fn a_damaged_list_of_sessions_does_not_cost_the_names() {
    let folder = Folder::new();
    let path = folder.0.join("sessions.json");
    assert_eq!(None, read_sessions(&path));
    let good = r#"{"names":[{"sessionId":"a","name":"Rosie"}]}"#;
    fs::write(&path, format!("\u{feff}{good}")).unwrap();
    assert_eq!(Some(good), read_sessions(&path).as_deref());
    // After a power cut
    for damaged in ["", "\0\0\0", r#"{"names":[{"ses"#] {
        fs::write(&path, damaged).unwrap();
        assert_eq!(Some(good), read_sessions(&path).as_deref(), "as it was at the last start");
    }
    // The person removed it.
    fs::remove_file(&path).unwrap();
    assert_eq!(None, read_sessions(&path));
}

// Files of this computer

#[test]
fn only_plain_local_markdown_files_are_opened() {
    for path in [r"\\evil\share\a.md", "//evil/share/a.md", r"/\evil/share/a.md", r"\??\UNC\evil\a.md", "a.md", "/etc/hostname", "", "/", "C:a.md"] {
        assert_eq!(local_doc::find(path), None, "{path}");
    }
}

#[test]
fn a_long_document_is_cut() {
    let folder = Folder::new();
    let read = |name: &str, content: &[u8]| {
        let path = folder.0.join(name);
        fs::write(&path, content).unwrap();
        local_doc::read(path.to_str().unwrap())
    };
    assert_eq!(read("a.md", "\u{feff}Grüße 👋\n".as_bytes()), "Grüße 👋\n");
    assert_eq!(read("b.MD", b"a\xffb"), "a\u{fffd}b");
    let long = read("c.md", "€".repeat(200_000).as_bytes());
    assert_eq!((long.chars().count(), long.ends_with("€\n…")), (100_002, true));
    assert_eq!(read("d.md", format!("a{}", "👋".repeat(60_000)).as_bytes()).encode_utf16().count(), 99_999 + 2);
    assert_eq!(local_doc::read("/nowhere/a.md"), "This file is not there any more.");
}

#[test]
fn this_computer_has_a_name_and_an_address() {
    assert!(!net::host_name().is_empty() && !net::machine_name().is_empty());
    assert!(net::local_address().parse::<std::net::Ipv4Addr>().is_ok());
}

// Made-up data

#[test]
fn the_demo_fills_the_room() {
    for busy in [false, true] {
        let store = SessionStore::new(Arc::new(SystemClock));
        demo_data::fill(&store, busy);
        let look = store.look();
        assert_eq!((look.tables.len(), look.sofa.len()), if busy { (12, 3) } else { (11, 5) });
        let mut timeline = Timeline::new();
        demo_data::fill_timeline(&mut timeline, &store);
        let shares = timeline.shares(time::now() - 12 * HOUR);
        assert_eq!(shares.len(), look.tables.len());
        assert!(shares.iter().all(|s| s.worked > MINUTE));
        let planned = look.tables.iter().find(|s| s.has_plan()).unwrap();
        let states: Vec<_> = planned.steps(time::now()).iter().map(|s| (s.state, s.took.is_some_and(|ms| ms >= 20 * SECOND))).collect();
        assert_eq!(states[2..5], [(StepState::Done, true), (StepState::Now, true), (StepState::Next, false)]);
        assert!(!planned.tip.is_empty() && !planned.task.is_empty());
        for step in 0..200 {
            demo_data::step(&store, step, busy);
        }
        assert!(store.snapshot().len() >= 10);
        assert!(busy || store.snapshot().iter().any(|s| !s.action.is_empty()));
    }
}

// The server

struct Hub {
    server: HubServer,
    store: Arc<SessionStore>,
    desk: Arc<AskDesk>,
    prompts: Arc<PromptDesk>,
    refused: Arc<Mutex<Vec<String>>>,
    folder: Folder,
}

impl Hub {
    fn new() -> Self {
        let folder = Folder::new();
        let mut settings = folder.load(format!(r#"{{"Key":"{KEY}"}}"#));
        settings.port = 0;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(SessionStore::new(clock.clone()));
        let desk = Arc::new(AskDesk::new(store.clone(), clock.clone()));
        let prompts = Arc::new(PromptDesk::new(clock));
        let refused = Arc::new(Mutex::new(Vec::new()));
        let list = refused.clone();
        let server = HubServer::start(store.clone(), desk.clone(), prompts.clone(), &settings, Box::new(move |text| list.lock().unwrap().push(text))).unwrap();
        Self { server, store, desk, prompts, refused, folder }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.server.port())).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        stream
    }

    /// Sends this and returns all that comes until they hang up.
    fn talk(&self, bytes: &[u8]) -> Vec<u8> {
        let mut stream = self.connect();
        let _ = stream.write_all(bytes);
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        answer
    }

    fn status(&self, bytes: &[u8]) -> u16 {
        status(&self.talk(bytes))
    }
}

/// Zero if there was no answer.
fn status(answer: &[u8]) -> u16 {
    String::from_utf8_lossy(answer).split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

fn post(path: &str, extra: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n{extra}\r\n", body.len()).into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

const CLOSE: &str = "Connection: close\r\n";

fn report(id: &str) -> SessionReport {
    SessionReport { sent_at: time::now(), machine: "PC".into(), session_id: id.into(), status: Some(SessionStatus::Working), ..Default::default() }
}

fn sealed(report: &SessionReport) -> Vec<u8> {
    envelope::seal(report, &[0xab; 32])
}

fn question(id: char) -> Ask {
    Ask { id: id.to_string().repeat(32), sent_at: time::now(), session_id: "s".into(), agent: String::new(), call: "c".into(), tool: "Bash".into(), text: "ls".into(), asked_at: time::now() }
}

#[test]
fn reports_arrive() {
    let hub = Hub::new();
    let answer = hub.talk(&post("/report", CLOSE, &sealed(&report("a"))));
    assert_eq!(answer, b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
    assert_eq!(hub.status(&post("/report", CLOSE, &sealed(&report("")))), 204);
    assert_eq!(hub.store.snapshot().len(), 1);
    assert!(hub.refused.lock().unwrap().is_empty());

    // Many on one connection, in one go.
    let two = [post("/report", "", &sealed(&report("b"))), post("/Report/?x", CLOSE, &sealed(&report("c")))].concat();
    assert_eq!(String::from_utf8(hub.talk(&two)).unwrap().matches("HTTP/1.1 204").count(), 2);
    assert_eq!(hub.store.snapshot().len(), 3);
}

#[test]
fn a_computer_hears_whether_claude_shall_be_asked_for_tips() {
    let hub = Hub::new();
    let ask = |id: &str| hub.status(&post(envelope::REPORT_PATH_TIPS, CLOSE, &sealed(&report(id))));
    assert_eq!((202, 204), (ask("a"), hub.status(&post("/report", CLOSE, &sealed(&report("b"))))), "an older one knows only 204");
    hub.server.set_monitoring(true);
    assert_eq!((204, 401), (ask("c"), hub.status(&post(envelope::REPORT_PATH_TIPS, CLOSE, b"nonsense"))));
    assert_eq!(3, hub.store.snapshot().len());
}

#[test]
fn a_website_cannot_make_the_app_warn() {
    let hub = Hub::new();
    assert_eq!(403, hub.status(&post("/report", "Origin: https://example.com\r\nConnection: close\r\n", b"nonsense")));
    assert!(hub.refused.lock().unwrap().is_empty());
}

#[test]
fn reports_arrive_over_ipv6() {
    let hub = Hub::new();
    let Ok(mut stream) = TcpStream::connect(("::1", hub.server.port())) else { return }; // This computer has none.
    stream.write_all(&post("/report", CLOSE, b"nonsense")).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    assert_eq!(status(&answer), 401);
    assert_eq!(*hub.refused.lock().unwrap(), ["The computer at ::1 uses another pairing key. Run the install command there again."]);
}

#[test]
fn chunks_in_any_pieces_and_waiting_for_a_go_ahead() {
    let hub = Hub::new();
    let body = sealed(&report("a"));
    let mut bytes = b"POST /report HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
    for part in body.chunks(37) {
        bytes.extend_from_slice(format!("{:X};x=y\r\n", part.len()).as_bytes());
        bytes.extend_from_slice(part);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(b"0\r\nMore: x\r\n\r\n");
    assert_eq!(hub.status(&bytes), 204);
    let mut stream = hub.connect();
    stream.set_nodelay(true).unwrap();
    for byte in bytes {
        stream.write_all(&[byte]).unwrap();
    }
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    assert_eq!(status(&answer), 204);

    let mut stream = hub.connect();
    stream.write_all(format!("POST /report HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: {}\r\n{CLOSE}\r\n", body.len()).as_bytes()).unwrap();
    let mut go = [0; 25];
    stream.read_exact(&mut go).unwrap();
    assert_eq!(&go, b"HTTP/1.1 100 Continue\r\n\r\n");
    stream.write_all(&body).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    assert_eq!(status(&answer), 204);
}

#[test]
fn what_is_wrong_gets_the_right_answer() {
    let hub = Hub::new();
    let good = sealed(&report("a"));
    let head = |lines: &str| format!("POST /report HTTP/1.1\r\n{lines}\r\n").into_bytes();
    let late = sealed(&SessionReport { sent_at: time::now() - 11 * MINUTE, ..report("a") });
    let cases: Vec<(&str, Vec<u8>, u16)> = vec![
        ("other key", post("/report", CLOSE, &envelope::seal(&report("a"), &[1; 32])), 401),
        ("nothing", post("/report", CLOSE, b""), 401),
        ("largest", post("/report", CLOSE, &vec![0; envelope::MAX_BYTES]), 401),
        ("too large", post("/report", CLOSE, &vec![0; envelope::MAX_BYTES + 1]), 413),
        ("much too large", post("/report", "", &vec![0; 5_000_000]), 413),
        ("clock", post("/report", CLOSE, &late), 409),
        ("no ask", post("/ask", CLOSE, &good), 401),
        ("other path", post("/x", CLOSE, &good), 404),
        ("get", b"GET /report HTTP/1.1\r\nHost: x\r\n\r\n".to_vec(), 405),
        ("no host", head("Content-Length: 1\r\n"), 400),
        ("two hosts", head("Host: a\r\nHost: b\r\n"), 400),
        ("two lengths", head("Host: a\r\nContent-Length: 1\r\nContent-Length: 1\r\n"), 400),
        ("negative", head("Host: a\r\nContent-Length: -1\r\n"), 400),
        ("endless", head("Host: a\r\nContent-Length: 99999999999999999999\r\n"), 400),
        ("fold", head("Host: a\r\n b\r\n"), 400),
        ("gzip", head("Host: a\r\nTransfer-Encoding: gzip\r\n"), 400),
        ("bad chunk", [head("Host: a\r\nTransfer-Encoding: chunked\r\n"), b"xyz\r\n".to_vec()].concat(), 400),
        ("large chunk", [head("Host: a\r\nTransfer-Encoding: chunked\r\n"), b"10001\r\n".to_vec()].concat(), 413),
        ("overflow", [head("Host: a\r\nTransfer-Encoding: chunked\r\n"), b"fffffffffffffffff\r\n".to_vec()].concat(), 400),
        ("endless chunk line", [head("Host: a\r\nTransfer-Encoding: chunked\r\n"), vec![b'1'; 40_000]].concat(), 400),
        ("long line", post(&format!("/{}", "a".repeat(9000)), "", b""), 414),
        ("long headers", head(&format!("Host: a\r\nA: {}\r\n", "b".repeat(33_000))), 431),
        ("many headers", head(&"A: b\r\n".repeat(101)), 431),
        ("version", b"PRI * HTTP/2.0\r\n\r\n".to_vec(), 505),
        ("encrypted", [b"\x16\x03\x01\x02\x00\x01\n".to_vec(), vec![0xfc; 300]].concat(), 400),
    ];
    for (name, bytes, expected) in cases {
        assert_eq!(hub.status(&bytes), expected, "{name}");
    }
    assert!(hub.store.snapshot().is_empty());
    let refused = hub.refused.lock().unwrap();
    assert!((1..=3).contains(&refused.len()) && refused[0] == "The computer at 127.0.0.1 uses another pairing key. Run the install command there again.", "{refused:?}");
}

#[test]
fn who_is_silent_or_slow_is_cut_off() {
    let hub = Hub::new();
    std::thread::scope(|all| {
        let run = |bytes: &'static [u8], every: Option<u64>, expected: u16, from: u64, to: u64| {
            let hub = &hub;
            all.spawn(move || {
                let start = Instant::now();
                let mut stream = hub.connect();
                stream.write_all(bytes).unwrap();
                if let Some(ms) = every {
                    while stream.write_all(b"a").is_ok() && start.elapsed() < Duration::from_secs(20) {
                        std::thread::sleep(Duration::from_millis(ms));
                    }
                }
                let mut answer = Vec::new();
                let _ = stream.read_to_end(&mut answer);
                assert!((every.is_some() && answer.is_empty()) || status(&answer) == expected, "{answer:?}");
                assert!((from..to).contains(&start.elapsed().as_secs()), "{:?}", start.elapsed());
            });
        };
        run(b"", None, 0, 5, 7);
        run(b"POST /rep", None, 408, 5, 7);
        run(b"POST /", Some(200), 408, 5, 8);
        run(b"POST /report HTTP/1.1\r\nHost: x\r\nContent-Length: 60000\r\n\r\nabc", None, 408, 3, 5);
        run(b"POST /report HTTP/1.1\r\nHost: x\r\nContent-Length: 60000\r\n\r\nabc", Some(50), 408, 3, 6);
    });
}

#[test]
fn an_answer_reaches_the_one_who_asked() {
    let hub = Hub::new();
    let key = [0xab; 32];
    std::thread::scope(|all| {
        let waiting = all.spawn(|| hub.talk(&post("/ask", "", &envelope::seal_ask(&question('a'), &key))));
        let start = Instant::now();
        while !hub.desk.answer(&"a".repeat(32), true) {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
        let answer = waiting.join().unwrap();
        let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let sealed = envelope::open_answer(&answer[at..], &key).unwrap();
        assert_eq!((status(&answer), sealed.id, sealed.allow), (200, "a".repeat(32), true));
    });
    let wrong = [Ask { id: "a".into(), ..question('b') }, Ask { text: "x".repeat(20_001), ..question('b') }];
    for ask in wrong {
        assert_eq!(hub.status(&post("/ask", "", &envelope::seal_ask(&ask, &key))), 401);
    }
    assert_eq!(hub.status(&post("/ask", "", &envelope::seal_ask(&Ask { sent_at: time::now() + 11 * MINUTE, ..question('b') }, &key))), 409);
}

/// Whoever listens on the network can send a message again without knowing the key.
#[test]
fn a_message_that_was_recorded_does_nothing_when_it_is_sent_again() {
    let hub = Hub::new();
    let send = |report: &SessionReport| {
        let bytes = post("/report", CLOSE, &sealed(report));
        assert_eq!(hub.status(&bytes), 204);
        bytes
    };
    let working = send(&SessionReport { sent_at: time::now() - 3 * MINUTE, ..report("a") });
    send(&SessionReport { status: Some(SessionStatus::NeedsYou), activity: Some("Allow Bash?".into()), ..report("a") });
    assert_eq!(hub.status(&working), 204);
    assert_eq!(hub.store.snapshot()[0].status, SessionStatus::NeedsYou);

    let ask = post("/ask", "", &envelope::seal_ask(&question('a'), &[0xab; 32]));
    hub.store.apply(&report("s"));
    std::thread::scope(|all| {
        let waiting = all.spawn(|| hub.talk(&ask));
        while hub.desk.for_session("s").is_empty() {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(hub.status(&ask), 409);
        assert!(hub.desk.answer(&"a".repeat(32), false));
        assert_eq!(status(&waiting.join().unwrap()), 200);
    });
}

#[test]
fn waiting_ends_when_the_reporter_hangs_up_or_the_server_stops() {
    let hub = Hub::new();
    let mut gone = hub.connect();
    gone.write_all(&post("/ask", "", &envelope::seal_ask(&question('a'), &[0xab; 32]))).unwrap();
    let mut stays = hub.connect();
    stays.write_all(&post("/ask", "", &envelope::seal_ask(&question('b'), &[0xab; 32]))).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    gone.shutdown(Shutdown::Both).unwrap();
    let start = Instant::now();
    let (port, desk) = (hub.server.port(), Arc::downgrade(&hub.desk));
    drop(hub);
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok(), "the port is free again");
    let mut said = Vec::new();
    let _ = stays.read_to_end(&mut said);
    assert_eq!("", String::from_utf8_lossy(&said), "it asks again when the app is back");
    while desk.strong_count() > 0 {
        assert!(start.elapsed() < Duration::from_secs(4), "a thread still waits");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_port_in_use_is_an_error() {
    let hub = Hub::new();
    let mut settings = hub.folder.load(format!(r#"{{"Key":"{KEY}"}}"#));
    settings.port = hub.server.port();
    let again = HubServer::start(hub.store.clone(), hub.desk.clone(), hub.prompts.clone(), &settings, Box::new(|_| {}));
    assert_eq!(again.err().map(|e| e.kind()), Some(ErrorKind::AddrInUse));
}

/// Memory of this process in KB.
fn memory() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    status.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().split(' ').next()?.parse().ok()).unwrap_or(0)
}

#[test]
fn hostile_connections_neither_stop_nor_bloat_it() {
    let hub = Hub::new();
    let before = memory();
    let (mut most, mut slowest) = (0, Duration::ZERO);
    let mut held = Vec::new();
    // A simple generator, so that a failure can be repeated.
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let good = post("/report", CLOSE, &sealed(&report("x")));
    for round in 0..3000_u32 {
        let mut stream = hub.connect();
        let mut bytes = match random(8) {
            0 => Vec::new(),
            1 => b"POST /report HTTP/1.1\r\nHost:".to_vec(),
            2 => (0..random(3000)).map(|i| (i * 31 % 256) as u8 ^ round as u8).collect(),
            3 => post("/report", "", &vec![7; 65_536])[..60_000].to_vec(),
            4 => b"POST /ask HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\nffff\r\nabc".to_vec(),
            5 => vec![b'\n'; 500],
            6 => post("/ask", "", &[5; 300]),
            _ => good.clone(),
        };
        if random(3) == 0 && !bytes.is_empty() {
            let at = random(bytes.len() as u64) as usize;
            bytes[at] ^= 1 << random(8);
        }
        let _ = stream.write_all(&bytes);
        // Most of them stay and never read or hang up.
        if random(4) > 0 {
            held.push(stream);
        }
        if held.len() > 400 {
            held.drain(..200);
        }
        if round % 100 == 99 {
            let start = Instant::now();
            assert_eq!(hub.status(&post("/report", CLOSE, &sealed(&report(&format!("r{round}"))))), 204);
            slowest = slowest.max(start.elapsed());
            most = most.max(memory());
        }
    }
    drop(held);
    println!("before {before} KB, most {most} KB, slowest report {slowest:?}");
    assert!(hub.store.snapshot().len() >= 30);
    assert!(slowest < Duration::from_secs(5), "{slowest:?}");
    assert!(most.saturating_sub(before) < 24_000, "{before} KB became {most} KB");
}

#[test]
fn a_prompt_reaches_the_computer_of_its_session() {
    let hub = Hub::new();
    let key = [0xab; 32];
    let ready = |id: char, done| Ready { id: id.to_string().repeat(32), reader: "r".repeat(32), sent_at: time::now(), sessions: vec!["s1".into()], done };
    let send = |ready: &Ready| post(Prompt::PATH, CLOSE, &envelope::seal_ready(ready, &key));
    let ask = |ready: &Ready| {
        let answer = hub.talk(&send(ready));
        let start = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        (status(&answer), envelope::open_prompt(&answer[start..], &key))
    };
    assert_eq!(401, hub.status(&post(Prompt::PATH, CLOSE, &envelope::seal_ready(&ready('0', None), &[1; 32]))));
    assert_eq!(409, hub.status(&send(&Ready { sent_at: time::now() - 3_600_000, ..ready('0', None) })));
    assert!(!hub.prompts.can_send("s1"));
    let long = "é\n\u{1}".repeat(Prompt::MAX_TEXT / 3);
    let first = std::thread::scope(|s| {
        let waiting = s.spawn(|| ask(&ready('1', None)));
        while !hub.prompts.can_send("s1") {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(hub.prompts.send("s1", &long));
        waiting.join().unwrap()
    });
    let prompt = first.1.unwrap();
    assert_eq!((200, "1".repeat(32), long.trim()), (first.0, prompt.to, prompt.text.as_str()));
    // The computer says how it went, and asks again. Closing the app ends the wait.
    let next = ready('2', Some(Outcome { id: prompt.id, problem: "No".into() }));
    let bytes = send(&next);
    let mut stream = hub.connect();
    stream.write_all(&bytes).unwrap();
    while hub.prompts.progress("s1") == Some(Progress::Sending) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(Some(Progress::Failed("No".into())), hub.prompts.progress("s1"));
    assert_eq!(409, hub.status(&bytes), "a recorded message");
}
