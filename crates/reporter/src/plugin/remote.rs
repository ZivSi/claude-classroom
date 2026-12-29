//! Claudes that T3 Code runs on another computer, such as a Linux server. Nothing of ours is installed there: T3 Code itself tells what they do.
//! The person makes a pairing code for that computer in T3 Code and pastes it into Settings. It gives us a key that can read chats and write into
//! them, for 30 days, and that the person can take back in T3 Code. We turn each step of a chat into the event that Claude Code would have given to
//! our hook, so all rules about sessions are the same as for the Claudes of this computer.

use super::room::{lock, Room};
use crate::files::{read_patiently, write_file};
use crate::guide::{readable, Problem, MAX_ANSWER};
use crate::json::Json;
use crate::t3_api::{self, T3Api};
use crate::{fingerprint, hook_translator, hub_link, local_files, log, plugin_t3, process};
use classroom_core::room_state::Computer;
use classroom_core::{near, text, time, Aside, SessionReport, Time, DAY, MINUTE, SECOND};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Asked again and again, so without the old chats and without the fields that have their usual value.
const SHELL: &str = "/api/orchestration/shell?omitOlderSettled=1&compactShell=1";
/// So the chats begin in which a Claude there answers a question about this program. They are never shown.
const QUESTION: &str = "classroom-guide-";
const QUESTION_PATIENCE: Duration = Duration::from_secs(90);
const FILE: &str = "computers.json";
const MOST: usize = 8;
/// T3 Code's own port, for a link without one.
const USUAL_PORT: u16 = 3773;
/// Whose ports lead to another computer. T3 Code reaches one with SSH through such a port, which is another one after each start.
/// The second one belongs to the Linux in Windows.
const TUNNELS: [&str; 2] = ["ssh", "wslrelay"];
/// How often we ask while somebody works and looks, while nobody works, and while nobody looks.
const SOON: Duration = Duration::from_millis(1000);
const LATER: Duration = Duration::from_millis(2500);
const SELDOM: Duration = Duration::from_secs(5);
/// Whoever does not answer is asked less and less often.
const PATIENCE: Duration = Duration::from_secs(20);
/// Whoever thinks for a long time is still there.
const STILL_THERE: i64 = 5 * MINUTE;
/// So the messages begin that T3 Code writes itself: an answer to a question from before a restart, the end of a limit, news of an agent or a pull request.
const GOES_ON: [&str; 6] =
    ["async-answer:", "approval-feedback:", "limit-resume:", "message:restart-continuation:", "message:delegated-task-question:", "message:pr-watch:"];
/// So long a chat that T3 Code cannot give is left alone.
const LEAVE_ALONE: Duration = Duration::from_secs(60);

const NO_CODE: &str = "This is no pairing link and no code. In T3 Code, a link begins with http.";
/// Only a tunnel is found without an address.
const NO_TUNNEL: &str = "No computer was found for this code. Put its address in front, as T3 Code shows it: 192.168.1.7:3773 ABCD1234";
const NOT_FOUND: &str = "That computer was not found. Connect to it in T3 Code first, then try again.";
const USED_UP: &str = "T3 Code did not take this code. It works only once and for a short time, so make a new one.";
const ENCRYPTED: &str = "Links with https do not work here. Connect through SSH in T3 Code, or use an address in your own network.";
const THIS_ONE: &str = "This is the T3 Code of this computer. Its Claudes are here already.";
const TOO_MANY: &str = "There are too many computers. Remove one first.";
const NOT_SAVED: &str = "The connection could not be saved. Is the disk full?";
const NOT_NEAR: &str = "This address is not in your own network, and Classroom never goes further. SSH in T3 Code works.";

/// A computer that the person has connected, as it is in our file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Link {
    environment: String,
    label: String,
    /// Where it answered last.
    address: String,
    key: String,
    until: Time,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Asking,
    Connected,
    Away,
    /// The key has run out, or the person took it back.
    Ended,
    /// Its T3 Code is older or newer than we know.
    Strange,
}

#[derive(Default)]
struct Links {
    all: Vec<(Link, State)>,
    /// Those with a thread that asks them.
    asked: HashSet<String>,
}

pub struct Remote {
    file: PathBuf,
    links: Mutex<Links>,
}

/// What the person pasted.
#[derive(Debug, PartialEq)]
struct Pairing {
    /// The name or address of the computer, and the port. None: only a code, so it is behind one of the tunnels.
    place: Option<(String, u16)>,
    code: String,
}

fn read_pairing(pasted: &str) -> Result<Pairing, &'static str> {
    let pasted = pasted.trim();
    let is_code = |code: &str| (4..=400).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b));
    let code_in = |link: &str| {
        let found = link.split(['#', '?', '&']).skip(1).find_map(|part| part.strip_prefix("token=")).map(unescaped);
        found.filter(|code| is_code(code)).ok_or(NO_CODE)
    };
    // T3 Code often gives only the code. The address, as T3 Code shows it, can stand before it.
    if let Some((place, code)) = pasted.split_once(char::is_whitespace) {
        let place = place.strip_prefix("http://").unwrap_or(place).trim_end_matches('/');
        let is_place = !place.contains(['/', '#', '?', '&', '@']);
        return if is_place && is_code(code.trim()) { read_pairing(&format!("http://{place}/#token={}", code.trim())) } else { Err(NO_CODE) };
    }
    if !pasted.contains("://") {
        return if is_code(pasted) { Ok(Pairing { place: None, code: pasted.into() }) } else { Err(NO_CODE) };
    }
    let code = code_in(pasted)?;
    // A link of T3 Code's website has the address of the computer in it. We only read that, and never open the website.
    let inner = pasted.split(['#', '?', '&']).skip(1).find_map(|part| part.strip_prefix("host=")).map(unescaped);
    let host = inner.as_deref().unwrap_or(pasted);
    let rest = host.strip_prefix("http://").or(if host.contains("://") { None } else { Some(host) }).ok_or(ENCRYPTED)?;
    let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if place.contains('@') {
        return Err(NO_CODE);
    }
    let (name, port) = match place.rsplit_once(':') {
        Some((name, port)) if !port.contains(']') => (name, port.parse().map_err(|_| NO_CODE)?),
        _ => (place, USUAL_PORT),
    };
    let name = name.trim_start_matches('[').trim_end_matches(']');
    if name.is_empty() || port == 0 {
        return Err(NO_CODE);
    }
    Ok(Pairing { place: Some((name.into(), port)), code })
}

/// "%3A" is a colon.
fn unescaped(text: &str) -> String {
    let mut parts = text.split('%');
    let mut out = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.get(..2).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                out.extend_from_slice(part.as_bytes().get(2..).unwrap_or_default());
            }
            None => {
                out.push(b'%');
                out.extend_from_slice(part.as_bytes());
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Asks only the local network for a name, never a name server.
fn addresses(name: &str, port: u16) -> Result<Vec<SocketAddr>, &'static str> {
    if let Ok(address) = name.parse::<IpAddr>() {
        return if near::is_near(address) { Ok(vec![(address, port).into()]) } else { Err(NOT_NEAR) };
    }
    if !near::is_near_name(name) {
        return Err(NOT_NEAR);
    }
    let found = hub_link::look_up(name, port).unwrap_or_default();
    Ok(found.into_iter().filter(|a| near::is_near(a.ip())).take(8).collect())
}

/// All that could be the other end of a tunnel.
fn tunnels() -> Vec<SocketAddr> {
    // Tests must not meet real ones.
    let mut ports = if cfg!(test) { Vec::new() } else { process::ports_of(&TUNNELS) };
    ports.sort_unstable();
    ports.dedup();
    ports.into_iter().take(40).map(|port| (Ipv4Addr::LOCALHOST, port).into()).collect()
}

/// The environment id of the T3 Code of this computer.
fn own_environment() -> String {
    std::fs::read_to_string(local_files::t3_home().join("userdata").join("environment-id")).unwrap_or_default().trim().to_owned()
}

impl Remote {
    pub fn load(folder: &std::path::Path) -> Remote {
        let file = folder.join(FILE);
        let all: Vec<Link> = read_patiently(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let all = all.into_iter().filter(|l| !l.environment.is_empty()).take(MOST).map(|l| (l, State::Asking)).collect();
        Remote { file, links: Mutex::new(Links { all, asked: HashSet::new() }) }
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.links).all.is_empty()
    }

    /// For the page, without the keys.
    pub fn list(&self) -> Vec<Computer> {
        let words = |link: &Link, state: State| match state {
            State::Asking => "Connecting...".to_owned(),
            State::Connected if link.until - time::now() < 3 * DAY => "Connected, but its link ends soon. Paste a new one.".into(),
            State::Connected => "Connected".into(),
            State::Away => "Does not answer. Is it connected in T3 Code?".into(),
            State::Ended => "Its link has ended. Paste a new one.".into(),
            State::Strange => "Its T3 Code has a version that Classroom does not know.".into(),
        };
        let shown = |(link, state): &(Link, State)| Computer {
            id: link.environment.clone(),
            name: link.label.clone(),
            state: words(link, *state),
            fine: *state == State::Connected && link.until - time::now() >= 3 * DAY || *state == State::Asking,
        };
        lock(&self.links).all.iter().map(shown).collect()
    }

    pub fn has(&self, environment: &str) -> bool {
        lock(&self.links).all.iter().any(|(l, _)| l.environment == environment)
    }

    fn find(&self, environment: &str) -> Option<Link> {
        lock(&self.links).all.iter().find(|(l, _)| l.environment == environment).map(|(l, _)| l.clone())
    }

    /// The way to a computer that the person has connected. Its key goes nowhere before that computer has said who it is.
    pub fn api(&self, environment: &str) -> Option<Result<T3Api, String>> {
        let link = self.find(environment)?;
        Some(self.reach(&link).map(|(api, _)| api))
    }

    /// At its last address, or else at another tunnel. Also how far its clock is behind ours.
    fn reach(&self, link: &Link) -> Result<(T3Api, i64), String> {
        let last = link.address.parse::<SocketAddr>().ok();
        let mut problem = String::from(NOT_FOUND);
        let mut knock = |address: SocketAddr| match T3Api::at(address, "").about() {
            Ok(about) if about.environment == link.environment => Some((T3Api::at(address, &link.key), about.clock)),
            Ok(_) => None,
            Err(e) => {
                if e == t3_api::OTHER_VERSION {
                    problem = e;
                }
                None
            }
        };
        if let Some(found) = last.and_then(&mut knock) {
            return Ok(found);
        }
        if last.is_none_or(|a| a.ip().is_loopback()) {
            for address in tunnels().into_iter().filter(|a| Some(*a) != last) {
                if let Some(found) = knock(address) {
                    self.change(&link.environment, |l| l.address = address.to_string());
                    return Ok(found);
                }
            }
        }
        Err(problem)
    }

    fn change(&self, environment: &str, work: impl FnOnce(&mut Link)) {
        let mut links = lock(&self.links);
        if let Some((link, _)) = links.all.iter_mut().find(|(l, _)| l.environment == environment) {
            work(link);
            let _ = self.save(&links); // Found again next time.
        }
    }

    fn save(&self, links: &Links) -> std::io::Result<()> {
        let all: Vec<&Link> = links.all.iter().map(|(l, _)| l).collect();
        write_file(&self.file, &serde_json::to_string(&all).unwrap_or_default(), true)
    }

    /// Returns whether that is news.
    fn set_state(&self, environment: &str, state: State) -> bool {
        let mut links = lock(&self.links);
        let known = links.all.iter_mut().find(|(l, _)| l.environment == environment);
        known.is_some_and(|(_, old)| std::mem::replace(old, state) != state)
    }

    /// Connects a computer. The error is for the person.
    pub fn link(&self, pasted: &str) -> Result<(), &'static str> {
        let pairing = read_pairing(pasted)?;
        let places = match &pairing.place {
            Some((name, port)) => addresses(name, *port)?,
            None => tunnels(),
        };
        // An address of the other computer itself, such as 127.0.0.1 there, leads nowhere from here, but a tunnel can.
        let mut other = Vec::new();
        if pairing.place.as_ref().is_some_and(|_| places.iter().all(|a| a.ip().is_loopback())) {
            other = tunnels();
        }
        let own = own_environment();
        let nobody = if pairing.place.is_some() { NOT_FOUND } else { NO_TUNNEL };
        let (mut problem, mut seen) = (nobody, HashSet::new());
        for address in places.into_iter().chain(other) {
            let about = match T3Api::at(address, "").about() {
                Ok(about) => about,
                Err(e) if e == t3_api::OTHER_VERSION => {
                    problem = "The T3 Code there has another version. Update T3 Code on both computers.";
                    continue;
                }
                Err(_) => continue,
            };
            if about.environment == own {
                problem = if problem == nobody { THIS_ONE } else { problem };
                continue;
            }
            // The same computer can answer at several addresses, and a code works only once.
            if !seen.insert(about.environment.clone()) {
                continue;
            }
            let api = T3Api::at(address, "");
            let Ok(Some((key, seconds))) = api.exchange(&pairing.code) else {
                problem = USED_UP;
                continue;
            };
            let label = if about.label.is_empty() { "Other computer".into() } else { about.label };
            let until = time::now() + seconds.clamp(0, 400 * 86_400) * SECOND;
            let link = Link { environment: about.environment, label, address: address.to_string(), key, until };
            let mut links = lock(&self.links);
            links.all.retain(|(l, _)| l.environment != link.environment);
            if links.all.len() >= MOST {
                return Err(TOO_MANY);
            }
            links.all.push((link, State::Asking));
            return self.save(&links).map_err(|_| NOT_SAVED);
        }
        Err(problem)
    }

    /// Forgets a computer and its key.
    /// A question about the program itself, for a Claude there. Its chat is gone again afterwards. None: nobody there can be asked.
    pub fn answer(&self, text: &str, is_wanted: &dyn Fn() -> bool) -> Option<Result<String, Problem>> {
        let links: Vec<Link> = lock(&self.links).all.iter().filter(|(_, state)| *state == State::Connected).map(|(link, _)| link.clone()).collect();
        links.iter().find_map(|link| {
            let (api, _) = self.reach(link).ok()?;
            let shell = ask(&api, SHELL).ok()?;
            // Where a Claude has worked last, one can work now.
            let is_claude = |thread: &&Value| ["claude", "opus", "sonnet", "haiku", "fable"].iter().any(|name| string(&thread["modelSelection"], "model").starts_with(name));
            let last = list(&shell, "threads").iter().filter(is_claude).max_by_key(|thread| moment(thread, "updatedAt"))?;
            let thread = format!("{QUESTION}{}", plugin_t3::new_id());
            let started = plugin_t3::start_question(&api, &thread, string(last, "projectId"), string(&last["modelSelection"], "instanceId"), text);
            let answer = started.map_err(Problem::Other).and_then(|()| wait_for_answer(&api, &thread, is_wanted));
            let _ = plugin_t3::delete_question(&api, &thread);
            Some(answer)
        })
    }

    pub fn unlink(&self, environment: &str) {
        let mut links = lock(&self.links);
        links.all.retain(|(l, _)| l.environment != environment);
        let _ = self.save(&links);
    }

    /// A thread for each computer that has none yet. It ends when the person removes the computer.
    pub fn follow(room: &Arc<Room>) {
        let remote = room.remote();
        let mut links = lock(&remote.links);
        let new: Vec<String> = links.all.iter().map(|(l, _)| l.environment.clone()).filter(|e| !links.asked.contains(e)).collect();
        for environment in new {
            let (room, mine) = (room.clone(), environment.clone());
            let work = move || {
                Reader::new(&mine).run(&room);
                lock(&room.remote().links).asked.remove(&mine);
            };
            if std::thread::Builder::new().stack_size(1 << 20).spawn(work).is_ok() {
                links.asked.insert(environment);
            }
        }
    }
}

/// What we know about a chat there.
#[derive(Default)]
struct Chat {
    /// A number for what the list said about it when we looked closely last.
    mark: String,
    /// The events that the room has heard of.
    told: HashSet<String>,
    /// When the last one was.
    last: Time,
    /// It has a character.
    is_shown: bool,
    is_away: bool,
    /// The other AI that has the chat instead of Claude. The person can give it back.
    other: Value,
    title: String,
    /// When T3 Code could not give it.
    failed: Option<Instant>,
}

/// Asks one computer again and again.
struct Reader {
    environment: String,
    chats: HashMap<String, Chat>,
    /// The number of the last change there.
    sequence: Value,
}

/// An event as Claude Code would have given it to our hook.
#[derive(Debug, PartialEq)]
struct Event {
    /// The same each time we see it.
    name: String,
    at: Time,
    hook: Value,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Prompt,
    Tool,
    /// An agent has begun or is done.
    Agent,
    /// Something in the background is done, and Claude goes on because of that.
    News,
    /// It asks the person, and nobody has answered yet.
    Asks,
    Answered,
    /// The turn is over.
    End,
}

/// So long are the names of our sessions of other computers. The same chat always has the same one, and with it the same character.
fn session_id(environment: &str, thread: &str) -> String {
    format!("t3-{}", fingerprint::of(&format!("{environment}\n{thread}"), 16).to_lowercase())
}

fn string<'a>(from: &'a Value, name: &str) -> &'a str {
    from[name].as_str().unwrap_or_default()
}

fn moment(from: &Value, name: &str) -> Option<Time> {
    from[name].as_str().and_then(time::parse)
}

fn list<'a>(from: &'a Value, name: &str) -> &'a [Value] {
    from[name].as_array().map_or(&[], Vec::as_slice)
}

fn is_busy(status: &str) -> bool {
    matches!(status, "preparing" | "queued" | "starting" | "running" | "waiting")
}

fn is_running(item: &Value) -> bool {
    matches!(string(item, "status"), "pending" | "running" | "waiting")
}

/// For the path of an address.
fn escaped(id: &str) -> String {
    id.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn about(link: &Link, thread: &str) -> SessionReport {
    SessionReport {
        machine: link.label.clone(),
        session_id: session_id(&link.environment, thread),
        account_id: Some(link.environment.clone()),
        account_name: Some(link.label.clone()),
        t3_environment: Some(link.environment.clone()),
        t3_thread: Some(thread.into()),
        ..Default::default()
    }
}

/// The only news in it.
fn hidden(link: &Link, thread: &str, hidden: bool, archived: bool) -> SessionReport {
    SessionReport { sent_at: time::now(), hidden: Some(hidden), archived, if_working: true, ..about(link, thread) }
}

impl Reader {
    fn new(environment: &str) -> Reader {
        Reader { environment: environment.into(), chats: HashMap::new(), sequence: Value::Null }
    }

    fn run(&mut self, room: &Room) {
        let remote = room.remote();
        let mut way: Option<(T3Api, i64)> = None;
        let mut failures = 0;
        let (mut last_problem, mut last_key) = (String::new(), String::new());
        while !room.is_stopping() {
            let Some(link) = remote.find(&self.environment) else { break };
            // A new link brings a new key.
            if last_key != link.key {
                // The person can have removed the computer in between, and everybody with it.
                (way, *self) = (None, Reader::new(&link.environment));
                last_key.clone_from(&link.key);
            }
            let result = match way.take() {
                Some(way) => Ok(way),
                None => remote.reach(&link),
            };
            let asked = result.and_then(|(api, clock)| self.look(room, &link, &api, clock).map(|busy| (api, clock, busy)));
            let (state, problem, wait) = match asked {
                Ok((api, clock, busy)) => {
                    way = Some((api, clock));
                    failures = 0;
                    let wait = if room.viewers() == 0 { SELDOM } else if busy { SOON } else { LATER };
                    (State::Connected, String::new(), wait)
                }
                Err(e) => {
                    failures = (failures + 1).min(8);
                    let wait = (SOON * (1 << failures)).min(if room.viewers() > 0 { SELDOM } else { PATIENCE });
                    let state = if e == ENDED { State::Ended } else if e == t3_api::OTHER_VERSION { State::Strange } else { State::Away };
                    (state, e, wait)
                }
            };
            if remote.set_state(&self.environment, state) {
                room.tell_page();
            }
            if problem != last_problem {
                if !problem.is_empty() {
                    log(room.state_dir(), &format!("plugin: {}: {problem}", link.label));
                }
                last_problem = problem;
            }
            // The key of a new link, or its removal, should not have to wait.
            let start = Instant::now();
            while start.elapsed() < wait && !room.is_stopping() && remote.find(&self.environment).is_some_and(|l| l.key == link.key) {
                std::thread::sleep(Duration::from_millis(250).min(wait));
                // Somebody has just opened the page.
                if wait == SELDOM && room.viewers() > 0 {
                    break;
                }
            }
        }
        if !room.is_stopping() {
            room.forget_computer(&self.environment);
        }
    }

    /// Reads what has changed. Returns whether somebody works there.
    fn look(&mut self, room: &Room, link: &Link, api: &T3Api, clock: i64) -> Result<bool, String> {
        let shell = ask(api, SHELL)?;
        let all = || list(&shell, "threads").iter().chain(list(&shell, "archivedThreads"));
        let busy = all().any(|t| is_busy(string(t, "status")));
        if !shell["threads"].is_array() {
            return Ok(false); // Not a list without chats: nobody has to leave.
        }
        let sequence = json!([shell["eventLogId"], shell["snapshotSequence"]]);
        if shell["snapshotSequence"].is_null() || sequence != self.sequence {
            let mut is_complete = true;
            for thread in all() {
                let Err(problem) = self.look_at(room, link, api, clock, thread, &shell) else { continue };
                // Without the computer or the key, nobody else can be asked either.
                if problem == ENDED || problem.starts_with(t3_api::NOT_REACHED) {
                    return Err(problem);
                }
                is_complete = false;
            }
            // Archived, deleted or settled long ago, perhaps while this program was off.
            let there: HashSet<&str> = all().map(|t| string(t, "id")).collect();
            for id in room.chats_of(&self.environment).into_iter().filter(|id| !there.contains(id.as_str())) {
                room.apply(&hidden(link, &id, true, true));
                self.chats.remove(&id);
            }
            self.sequence = if is_complete { sequence } else { Value::Null };
        }
        for thread in all().filter(|t| is_busy(string(t, "status"))) {
            let id = string(thread, "id");
            let Some(chat) = self.chats.get_mut(id).filter(|c| c.is_shown && time::now() - c.last > STILL_THERE) else { continue };
            // The room forgets who has said nothing for a day, for example while this computer slept. The next look tells it everything again.
            if room.last_word(&session_id(&self.environment, id)).is_none() {
                self.sequence = Value::Null;
                continue;
            }
            chat.last = time::now();
            room.apply(&SessionReport { sent_at: chat.last, ..about(link, id) });
        }
        Ok(busy)
    }

    fn look_at(&mut self, room: &Room, link: &Link, api: &T3Api, clock: i64, thread: &Value, shell: &Value) -> Result<(), String> {
        let (id, lineage) = (string(thread, "id"), &thread["lineage"]);
        // The agents that Claude Code itself starts have a chat there too. They belong to their Claude, as at home.
        let is_agent = lineage["relationshipToParent"] == "subagent";
        if id.is_empty() || id.starts_with(QUESTION) || is_agent && thread["creationSource"] == "provider" {
            return Ok(());
        }
        let archived = !thread["archivedAt"].is_null() || !thread["deletedAt"].is_null();
        let is_away = archived || thread["settledOverride"] == "settled";
        let key = session_id(&self.environment, id);
        let known = room.last_word(&key);
        let chat = self.chats.entry(id.to_owned()).or_default();
        if chat.is_shown && known.is_none() && is_busy(string(thread, "status")) {
            *chat = Chat::default();
        }
        // It can be in the list for a long time before it is read.
        let is_new = chat.mark.is_empty();
        if let Some((last, was_away, _)) = known.filter(|_| is_new) {
            // From before the helper has started again.
            (chat.is_shown, chat.last, chat.is_away) = (true, last, was_away);
        }
        if chat.is_away != is_away {
            chat.is_away = is_away;
            if chat.is_shown {
                room.apply(&hidden(link, id, is_away, archived));
            }
        }
        let status = string(thread, "status");
        let touched = moment(thread, "latestRunCompletedAt").or(moment(thread, "latestRunRequestedAt"));
        // What was finished long before the computer was connected does not come to the table.
        let is_old = !is_busy(status) && touched.is_none_or(|at| time::now() - at - clock > DAY);
        if !chat.other.is_null() && chat.other == *instance(thread) || !chat.is_shown && (is_away || is_old) {
            return Ok(());
        }
        let title = text::clean(string(thread, "title"), 200);
        if chat.is_shown && chat.title != title {
            chat.title.clone_from(&title);
            room.apply(&SessionReport { sent_at: time::now(), t3_title: Some(title.clone()), if_working: true, ..about(link, id) });
        }
        let mark = ["updatedAt", "status", "latestRunId", "itemCount", "pendingRuntimeRequest", "runningSubagentCount", "hasActionableProposedPlan"].map(|name| thread[name].to_string()).concat();
        if chat.mark == mark {
            return Ok(());
        }
        if chat.failed.is_some_and(|at| at.elapsed() < LEAVE_ALONE) {
            return Err("One chat cannot be read.".into());
        }
        let start = Instant::now();
        // If nobody is there at all, that is not because of this chat.
        let is_its_own = |problem: &str| !problem.starts_with(t3_api::NOT_REACHED) || start.elapsed() > Duration::from_secs(5);
        let whole = ask(api, &bounded(id)).inspect_err(|e| chat.failed = is_its_own(e).then(Instant::now))?;
        (chat.mark, chat.failed) = (mark, None);
        let projection = &whole["projection"];
        if let Some(driver) = driver(thread, projection).filter(|d| *d != "claudeAgent") {
            if !driver.is_empty() {
                chat.other = instance(thread).clone();
                if chat.is_shown {
                    room.apply(&hidden(link, id, true, false));
                }
            }
            return Ok(());
        }
        if !std::mem::take(&mut chat.other).is_null() && chat.is_shown && !is_away {
            room.apply(&hidden(link, id, false, false));
        }
        let mut events = events(thread, projection);
        events.iter_mut().for_each(|e| e.at = (e.at + clock).min(time::now()));
        put_in_order(&mut events);
        if is_new {
            // What the room knows already, or what belongs to earlier tasks.
            let latest = || events.iter().rposition(|e| e.kind == Kind::Prompt).unwrap_or(0);
            let (from, last, is_over) = known.map_or_else(|| (latest(), Time::MAX, true), |(last, _, is_over)| (events.len(), last, is_over));
            let is_told = |e: &Event| e.at <= last && (is_over || e.kind != Kind::End);
            chat.told.extend(events.iter().take(from).filter(|e| is_told(e)).map(|e| e.name.clone()));
        }
        only_news(&mut events, &mut chat.told);
        let facts = facts(thread, projection, shell);
        let parent = lineage["parentThreadId"].as_str().filter(|_| is_agent || lineage["workflowStep"] == true || id.starts_with(Aside::THREAD));
        let mut last = chat.last;
        let mut reports = Vec::new();
        for event in events {
            let hook = event.hook.to_string();
            let Some(report) = Json::parse(&hook).ok().and_then(|hook| hook_translator::translate(&hook, event.at, &link.label, true)) else { continue };
            last = event.at.max(last + 1);
            let is_agents = report.agent.as_deref().is_some_and(|a| !a.is_empty());
            let mut report = SessionReport { sent_at: last, session_id: key.clone(), rank: 0, t3_parent: parent.map(str::to_owned), t3_title: Some(title.clone()), ..report };
            let place = about(link, id);
            (report.account_id, report.account_name, report.t3_environment, report.t3_thread) = (place.account_id, place.account_name, place.t3_environment, place.t3_thread);
            if !is_agents {
                (report.folder, report.cwd, report.model) = (facts.folder.clone(), facts.cwd.clone(), facts.model.clone());
                (report.context, report.context_size) = (facts.context, facts.context_size.or(report.context_size));
            }
            // A side chat has nothing but its answer.
            if id.starts_with(Aside::THREAD) && event.hook["hook_event_name"] == "Stop" {
                report.said = Some(text::clean(&hook_translator::sort_out(string(&event.hook, "last_assistant_message")).said, 1500));
            }
            // The files are on the other computer, and nobody can read them from here.
            report.docs = None;
            // What the person wrote can be too long ago. The name of the chat says what it is about.
            if known.is_none() && !chat.is_shown && reports.is_empty() && report.task.is_none() {
                report.task = Some(title.clone()).filter(|t| !t.is_empty());
            }
            reports.push(report);
        }
        chat.last = last;
        chat.is_shown |= !reports.is_empty();
        chat.title = title;
        reports.iter().for_each(|report| room.apply(report));
        if is_away {
            room.apply(&hidden(link, id, true, archived));
        }
        Ok(())
    }
}

fn wait_for_answer(api: &T3Api, thread: &str, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
    let end = Instant::now() + QUESTION_PATIENCE;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(600));
        if !is_wanted() {
            return Err(Problem::Left);
        }
        let whole = ask(api, &bounded(thread)).map_err(Problem::Other)?;
        let projection = &whole["projection"];
        let Some(run) = list(projection, "runs").last() else { continue };
        if string(run, "status") == "waiting" {
            return Err(Problem::Other("it wanted to do something instead of answering".into()));
        }
        // As if it were a chat of the room.
        let about = json!({ "status": run["status"], "latestRunId": run["id"], "latestRunCompletedAt": run["completedAt"], "updatedAt": time::format(time::now()), "lastErrorClass": run["errorClass"] });
        let said = list(projection, "visibleTurnItems").iter().map(|v| &v["item"]).rfind(|item| item["type"] == "assistant_message").map_or("", |item| words(projection, item));
        let Some(last) = end_of_turn(&about, projection, said, Vec::new()) else { continue };
        let said = readable(said, MAX_ANSWER);
        return match string(&last.hook, "hook_event_name") {
            "Stop" if !said.is_empty() => Ok(said),
            "StopFailure" => Err(Problem::Other("the run there failed".into())),
            other => Err(Problem::Other(format!("it ended with {other}"))),
        };
    }
    Err(Problem::Slow)
}

/// One chat, without what is long and not needed.
pub fn bounded(thread: &str) -> String {
    format!("/api/orchestration/threads/{}/bounded?compactTurnItems=1&compactItemBodies=1", escaped(thread))
}

/// How `look` says that the key is no longer good.
const ENDED: &str = "Its link has ended.";

pub fn ask(api: &T3Api, path: &str) -> Result<Value, String> {
    match api.http("GET", path, "")? {
        (200, text) => serde_json::from_str(&text).map_err(|_| "T3 Code gave an answer that is no JSON.".into()),
        (401 | 403, _) => Err(ENDED.into()),
        (status, _) => Err(format!("T3 Code answered with {status}.")),
    }
}

/// The name of the AI in the settings of T3 Code.
fn instance(thread: &Value) -> &Value {
    let (own, wanted) = (&thread["providerInstanceId"], &thread["modelSelection"]["instanceId"]);
    if own.is_null() { wanted } else { own }
}

/// Which AI it is. The list itself does not say.
fn driver<'a>(thread: &Value, projection: &'a Value) -> Option<&'a str> {
    let threads = list(projection, "providerThreads");
    let found = threads.iter().find(|t| t["id"] == thread["activeProviderThreadId"]).or(threads.last()).or(list(projection, "providerSessions").last())?;
    found["driver"].as_str()
}

#[derive(Default)]
struct Facts {
    folder: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    context: Option<i64>,
    context_size: Option<i64>,
}

fn facts(thread: &Value, projection: &Value, shell: &Value) -> Facts {
    let some = |text: &str| Some(text.to_owned()).filter(|t| !t.is_empty());
    let project = list(shell, "projects").iter().find(|p| p["id"] == thread["projectId"]);
    let folder = project.and_then(|p| some(string(p, "workspaceRoot")));
    let session = list(projection, "providerSessions").last();
    let used = list(projection, "providerTurns").iter().rev().find_map(|t| t["tokenUsage"]["usedTokens"].as_i64().map(|used| (used, t["tokenUsage"]["maxTokens"].as_i64())));
    Facts {
        cwd: session.and_then(|s| some(string(s, "cwd"))).or_else(|| some(string(thread, "worktreePath"))).or_else(|| folder.clone()),
        folder,
        model: some(string(&thread["modelSelection"], "model")),
        context: used.map(|(used, _)| used).filter(|used| *used > 0),
        context_size: used.and_then(|(_, most)| most).filter(|most| *most > 0),
    }
}

/// T3 Code sends a long text only once.
fn words<'a>(projection: &'a Value, item: &'a Value) -> &'a str {
    match string(item, "text") {
        "" => list(projection, "messages").iter().find(|m| m["id"] == item["messageId"] && !m["id"].is_null()).map_or("", |m| string(m, "text")),
        text => text,
    }
}

/// All that has happened in a chat, as far as T3 Code tells it.
fn events(thread: &Value, projection: &Value) -> Vec<Event> {
    let mut all = Vec::new();
    let words = |item: &Value| words(projection, item).to_owned();
    let (mut said, mut agents, mut names) = (String::new(), Vec::new(), Vec::new());
    for item in list(projection, "visibleTurnItems").iter().map(|v| &v["item"]) {
        let (id, kind) = (string(item, "id"), string(item, "type"));
        // A side chat also shows what came before it.
        if id.is_empty() || !item["threadId"].is_null() && item["threadId"] != thread["id"] {
            continue;
        }
        let started = moment(item, "startedAt").or(moment(item, "updatedAt")).unwrap_or_default();
        let ended = moment(item, "completedAt").or(moment(item, "updatedAt")).unwrap_or(started).max(started);
        let mut add = |end: bool, kind: Kind, hook: Value| all.push(Event { name: format!("{id}{}", if end { ">" } else { "<" }), at: if end { ended } else { started }, hook: with_id(hook), kind });
        let is_open = is_running(item);
        // What Claude asks counts only while it waits for the answer.
        let mut asks = |first: Value, answered: Value| if is_open { add(false, Kind::Asks, first) } else { add(true, Kind::Answered, answered) };
        match kind {
            // T3 Code writes it so that Claude goes on with its task, which stays.
            "user_message" if item["idleCompaction"].is_null() && GOES_ON.iter().any(|start| string(item, "messageId").starts_with(start)) => {
                said.clear();
                add(false, Kind::News, json!({ "hook_event_name": "UserPromptSubmit", "prompt": "<task-notification>" }));
            }
            "user_message" if item["idleCompaction"].is_null() => {
                said.clear();
                add(false, Kind::Prompt, json!({ "hook_event_name": "UserPromptSubmit", "prompt": words(item) }));
            }
            "assistant_message" => said = words(item),
            "subagent" if item["origin"] == "provider_native" => {
                let agent = fingerprint::of(id, 8);
                let name = item["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Agent");
                names.push((name, agent.clone()));
                if is_open {
                    agents.push(json!({ "type": "subagent", "status": "running", "id": agent, "agent_type": name }));
                }
                add(false, Kind::Agent, json!({ "hook_event_name": "SubagentStart", "agent_id": agent, "agent_type": name }));
                if !is_open {
                    add(true, Kind::Agent, json!({ "hook_event_name": "SubagentStop", "agent_id": agent, "agent_type": name }));
                }
            }
            "todo_list" => {
                let state = |step: &Value| match string(step, "status") {
                    "running" => "in_progress",
                    "completed" => "completed",
                    _ => "pending",
                };
                let steps: Vec<Value> = list(item, "steps").iter().map(|s| json!({ "content": s["text"], "status": state(s) })).collect();
                let hook = json!({ "hook_event_name": "PostToolUse", "tool_name": "TodoWrite", "tool_input": { "todos": steps } });
                // The same list changes again and again.
                let at = moment(item, "updatedAt").unwrap_or(ended);
                all.push(Event { name: format!("{id}={}", fingerprint::of(&hook.to_string(), 8)), at, hook: with_id(hook), kind: Kind::Tool });
            }
            "user_input_request" => {
                let of = |event: &str| json!({ "hook_event_name": event, "tool_name": "AskUserQuestion", "tool_input": { "questions": item["questions"] } });
                asks(of("PreToolUse"), of("PostToolUse"));
            }
            "approval_request" => {
                let prompt = item["prompt"].as_str().or(item["reason"].as_str()).unwrap_or_default();
                let (tool, input) = match string(item, "requestKind") {
                    "command" => ("Bash", json!({ "command": prompt })),
                    "file-change" => ("Edit", json!({ "description": prompt })),
                    "file-read" => ("Read", json!({ "description": prompt })),
                    _ => (item["appName"].as_str().unwrap_or("Tool"), json!({ "description": prompt })),
                };
                let mut of = json!({ "tool_name": tool, "tool_input": input });
                // One in the background asks beside the turn, under its own name. What the others do is no answer.
                if let Some(agent) = names.iter().find(|(name, _)| item["runId"].is_null() && item["appName"].as_str() == Some(name)) {
                    (of["agent_id"], of["agent_type"]) = (agent.1.as_str().into(), agent.0.into());
                }
                let of = |event: &str| {
                    let mut hook = of.clone();
                    hook["hook_event_name"] = event.into();
                    hook
                };
                asks(of("PermissionRequest"), of("PostToolUse"));
            }
            "run_interrupt_request" => {}
            // As Claude Code says it at home. Without a turn it is only a note, and nobody works.
            "notification" if !item["runId"].is_null() => {
                let news = format!("<task-notification>\n<summary>{}</summary>", string(item, "summary"));
                add(false, Kind::News, json!({ "hook_event_name": "UserPromptSubmit", "prompt": news }));
            }
            // It wants a password, a sign-in or something else that only the person has.
            kind if kind.ends_with("_request") => {
                let of = |what: &str| json!({ "hook_event_name": "Notification", "notification_type": what });
                asks(of("elicitation_dialog"), of("elicitation_response"));
            }
            _ => {
                let Some((tool, input)) = tool_of(kind, item) else { continue };
                let of = |event: &str| json!({ "hook_event_name": event, "tool_name": tool, "tool_input": input });
                add(false, Kind::Tool, of("PreToolUse"));
                if string(item, "status") == "failed" {
                    let mut hook = of("PostToolUseFailure");
                    hook["error"] = item["output"].as_str().unwrap_or_default().into();
                    add(true, Kind::Tool, hook);
                } else if string(item, "status") == "completed" {
                    let mut hook = of("PostToolUse");
                    if kind == "command_execution" {
                        hook["tool_response"] = result_of(thread, item, ended - started);
                    }
                    add(true, Kind::Tool, hook);
                }
            }
        }
    }
    all.extend(end_of_turn(thread, projection, &said, agents));
    let mode = if thread["interactionMode"] == "plan" { "plan" } else { "default" };
    all.iter_mut().for_each(|e| e.hook["permission_mode"] = mode.into());
    all
}

/// T3 Code leaves out what a command wrote, and also calls one done that only went on in the background. That one ends at once, or is in its list.
fn result_of(thread: &Value, item: &Value, took: i64) -> Value {
    let goes_on = list(thread, "pendingBackgroundTasks").iter().any(|task| task["kind"] == "command");
    if goes_on || took < SECOND || item["outputIndicatesFailure"] == true { json!({ "backgroundTaskId": "" }) } else { json!({}) }
}

/// What still waits for the person comes last, and the end of the turn before that: both hold until something new begins.
fn put_in_order(events: &mut Vec<Event>) {
    if let Some(end) = events.iter().find(|e| e.kind == Kind::End).map(|e| e.at) {
        // A command in the background can end later. Nobody works because of that.
        events.retain(|e| e.kind != Kind::Tool || e.at <= end);
    }
    events.sort_by_key(|e| (match e.kind { Kind::Asks => 2, Kind::End => 1, _ => 0 }, e.at));
}

/// Leaves out what the room has heard. But an answer or a new prompt hides that the turn is over or that somebody else still asks, so that is told again.
fn only_news(events: &mut Vec<Event>, told: &mut HashSet<String>) {
    let (mut is_hidden, mut hides_asks) = (false, false);
    events.retain(|e| {
        let is_news = told.insert(e.name.clone()) || e.kind == Kind::End && is_hidden || e.kind == Kind::Asks && (hides_asks || is_hidden && e.hook["agent_id"].is_null());
        is_hidden |= is_news && !matches!(e.kind, Kind::Asks | Kind::End);
        hides_asks |= is_news && matches!(e.kind, Kind::Prompt | Kind::News | Kind::Answered | Kind::End);
        is_news
    });
}

fn with_id(mut hook: Value) -> Value {
    hook["session_id"] = "s".into(); // Replaced later: an event needs one.
    hook
}

/// What Claude did, in the words of Claude Code.
fn tool_of<'a>(kind: &str, item: &'a Value) -> Option<(&'a str, Value)> {
    Some(match kind {
        // T3 Code itself makes the folder ready.
        "command_execution" if string(item, "id").contains("workspace-preparation") => return None,
        "command_execution" => {
            let mut input = json!({ "command": item["input"] });
            if item["description"].is_string() {
                input["description"] = item["description"].clone();
            }
            ("Bash", input)
        }
        "file_change" => (if item["operation"] == "create" { "Write" } else { "Edit" }, json!({ "file_path": item["fileName"] })),
        "file_search" => ("Grep", json!({ "pattern": item["pattern"] })),
        "web_search" => ("WebSearch", json!({ "query": item["patterns"][0] })),
        // A question is an item of its own.
        "dynamic_tool" => (item["toolName"].as_str().filter(|n| !matches!(*n, "AskUserQuestion" | "ExitPlanMode"))?, item["input"].clone()),
        _ => return None,
    })
}

fn end_of_turn(thread: &Value, projection: &Value, said: &str, agents: Vec<Value>) -> Option<Event> {
    let status = string(thread, "status");
    let run = string(thread, "latestRunId");
    if run.is_empty() || is_busy(status) {
        return None;
    }
    let of_run = list(projection, "runs").iter().find(|r| r["id"] == run);
    let at = moment(thread, "latestRunCompletedAt").or(of_run.and_then(|r| moment(r, "completedAt"))).or(moment(thread, "updatedAt"))?;
    let status = of_run.map_or(status, |r| string(r, "status"));
    let (hook, kind) = match status {
        "completed" if thread["hasActionableProposedPlan"] == true => (json!({ "hook_event_name": "PreToolUse", "tool_name": "ExitPlanMode", "tool_input": {} }), "plan".to_owned()),
        // Again when the last of its agents in the background is done.
        "completed" | "idle" | "" => (json!({ "hook_event_name": "Stop", "last_assistant_message": said, "background_tasks": agents }), format!("done{}", agents.len())),
        "failed" => {
            let class = thread["lastErrorClass"].as_str().unwrap_or("unknown");
            (json!({ "hook_event_name": "StopFailure", "error": class, "last_assistant_message": thread["lastError"] }), "failed".to_owned())
        }
        "interrupted" | "cancelled" | "rolled_back" => (json!({ "hook_event_name": "Interrupt" }), "stopped".to_owned()),
        _ => return None,
    };
    Some(Event { name: format!("{run}={kind}"), at, hook: with_id(hook), kind: Kind::End })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use classroom_core::room_state::{RoomAct, RoomState};
    use classroom_core::{Session, SessionStatus};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::path::Path;

    #[test]
    fn understands_what_people_paste() {
        let place = |text: &str| read_pairing(text).map(|p| (p.place, p.code));
        let at = |name: &str, port| Some((name.to_owned(), port));
        assert_eq!(Ok((None, "BPY3U82R5AC6".into())), place("  BPY3U82R5AC6\n"));
        assert_eq!(Ok((at("192.168.1.7", 3773), "ABCD1234".into())), place("http://192.168.1.7:3773/pair#token=ABCD1234"));
        assert_eq!(Ok((at("my-linux.local", USUAL_PORT), "ABCD1234".into())), place("http://my-linux.local/pair?token=ABCD1234"));
        assert_eq!(Ok((at("fd12::1", 80), "ABCD1234".into())), place("http://[fd12::1]:80/pair#token=ABCD1234"));
        // The website of T3 Code only stands in the link. Nobody opens it.
        assert_eq!(Ok((at("10.0.0.5", 3773), "ABCD1234".into())), place("https://app.example/pair?host=http%3A%2F%2F10.0.0.5%3A3773#token=ABCD1234"));
        assert_eq!(Ok((at("10.0.0.5", 3773), "ABCD1234".into())), place("10.0.0.5:3773 ABCD1234"));
        assert_eq!(Ok((at("my-linux", USUAL_PORT), "ABCD1234".into())), place(" http://my-linux/  ABCD1234 "));
        assert_eq!(Err(ENCRYPTED), place("https://10.0.0.5:3773/pair#token=ABCD1234"));
        for bad in ["", "two words here", "a/b ABCD1234", "http://10.0.0.5/#token=ABCD1234 ABCD1234", "https://a ABCD1234", "http://10.0.0.5:3773/pair", "http://10.0.0.5:99999/#token=ABCD1234", "http://#token=ABCD1234", "http://a@b/#token=ABCD1234", "http://10.0.0.5/#token=%0d%0aX", "é"] {
            assert!(read_pairing(bad).is_err(), "{bad}");
        }
        assert_eq!("a:%zé%", unescaped("a%3A%z%C3%A9%"));
    }

    #[test]
    fn goes_no_further_than_the_own_network() {
        for far in ["8.8.8.8", "example.com", "100.64.1.2", "2001:db8::1"] {
            assert_eq!(Err(NOT_NEAR), addresses(far, 80), "{far}");
        }
        assert_eq!(Ok(vec!["192.168.1.7:80".parse().unwrap()]), addresses("192.168.1.7", 80));
    }

    /// A T3 Code of another computer, as far as we ask it. What it says can be changed while it runs.
    struct There {
        port: u16,
        says: Arc<Mutex<Says>>,
    }

    #[derive(Default)]
    struct Says {
        environment: String,
        shell: Value,
        chats: HashMap<String, Value>,
        /// All that was asked, with the keys.
        asked: Vec<String>,
        is_revoked: bool,
    }

    const KEY: &str = "abcdefghijklmnopqrstuvwxyz.123";

    impl There {
        fn new() -> There {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let says = Arc::new(Mutex::new(Says { environment: "env-far".into(), shell: json!({ "threads": [], "projects": [] }), ..Default::default() }));
            let mine = says.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut reader = BufReader::new(stream);
                    let mut head = String::new();
                    while reader.read_line(&mut head).is_ok_and(|n| n > 2) {}
                    let length = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).and_then(|l| l.trim().parse().ok()).unwrap_or(0);
                    let mut body = String::new();
                    let _ = (&mut reader).take(length).read_to_string(&mut body);
                    let mut says = lock(&mine);
                    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                    let has_key = head.contains(&format!("Authorization: Bearer {KEY}\r\n"));
                    says.asked.push(format!("{path} {has_key} {body}"));
                    let (status, answer) = match path.split('?').next().unwrap() {
                        "/.well-known/t3/environment" => (200, json!({ "environmentId": says.environment, "label": "linux-box", "orchestrationProtocolVersion": 2 })),
                        "/oauth/token" if body.contains("subject_token=GOODCODE") => (200, json!({ "access_token": KEY, "expires_in": 2_592_000 })),
                        "/oauth/token" => (400, json!({})),
                        _ if !has_key || says.is_revoked => (401, json!({})),
                        "/api/orchestration/shell" => (200, says.shell.clone()),
                        chat => says.chats.iter().find(|(id, _)| chat.contains(&escaped(id))).map_or((404, json!({})), |(_, c)| (200, json!({ "projection": c }))),
                    };
                    let answer = answer.to_string();
                    let _ = write!(reader.get_mut(), "HTTP/1.1 {status} x\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
                }
            });
            There { port, says }
        }

        fn link(&self) -> String {
            format!("http://127.0.0.1:{}/pair#token=GOODCODE", self.port)
        }
    }

    fn ago(seconds: i64) -> String {
        time::format(time::now() - seconds * SECOND)
    }

    fn thread(id: &str, status: &str) -> Value {
        json!({ "id": id, "projectId": "p", "title": "Faster search", "status": status, "latestRunId": "r1", "latestRunRequestedAt": ago(60),
            "latestRunCompletedAt": if is_busy(status) { Value::Null } else { ago(2).into() }, "updatedAt": ago(1), "itemCount": 3, "activeProviderThreadId": "pt",
            "modelSelection": { "model": "some-model" }, "lineage": { "relationshipToParent": null } })
    }

    fn chat(id: &str, run: &str, items: Vec<Value>) -> Value {
        let items: Vec<Value> = items.into_iter().map(|mut item| {
            item["threadId"] = id.into();
            json!({ "item": item })
        }).collect();
        json!({ "runs": [{ "id": "r1", "status": run }], "providerThreads": [{ "id": "pt", "driver": "claudeAgent" }], "providerSessions": [{ "cwd": "/srv/shop/api" }],
            "providerTurns": [{ "tokenUsage": { "usedTokens": 5000, "maxTokens": 200_000 } }], "messages": [{ "id": "m9", "text": "All 12 tests pass." }], "visibleTurnItems": items })
    }

    fn prompt() -> Value {
        json!({ "id": "i1", "type": "user_message", "status": "completed", "text": "Make the search faster", "startedAt": ago(50), "completedAt": ago(50) })
    }

    fn room(temp: &TempDir) -> Arc<Room> {
        std::fs::create_dir_all(temp.path("plugin")).unwrap();
        Arc::new_cyclic(|me| Room::load(Path::new(&temp.path("")), me.clone()))
    }

    fn state(room: &Room) -> RoomState {
        serde_json::from_str(&room.latest().1).unwrap()
    }

    /// Asks once, as the thread does again and again.
    fn look(room: &Room, reader: &mut Reader) -> Result<bool, String> {
        let link = room.remote().find("env-far").unwrap();
        let (api, clock) = room.remote().reach(&link)?;
        reader.look(room, &link, &api, clock)
    }

    /// Connected, but without the thread that asks.
    fn connected(there: &There, temp: &TempDir) -> (Arc<Room>, Reader) {
        let room = room(temp);
        room.remote().link(&there.link()).unwrap();
        (room, Reader::new("env-far"))
    }

    fn only(room: &Room) -> Session {
        let state = state(room);
        assert_eq!(1, state.tables.len() + state.sofa.len() + state.helpers.len());
        [state.tables, state.sofa, state.helpers].concat().remove(0)
    }

    #[test]
    fn the_times_there_decide_what_helps_a_claude_there() {
        let item = |n: usize, kind: &str, from: i64, until: i64, more: Value| {
            let mut item = json!({ "id": format!("x{n}"), "type": kind, "status": "completed", "startedAt": ago(from), "completedAt": ago(until) });
            more.as_object().unwrap().iter().for_each(|(name, value)| item[name] = value.clone());
            item
        };
        let edit = |n, from| item(n, "file_change", from, from - 1, json!({ "fileName": "/srv/a.rs" }));
        let test = |n, from, until, more: Value| {
            let mut test = item(n, "command_execution", from, until, json!({ "input": "cargo test", "outputOmitted": true }));
            more.as_object().unwrap().iter().for_each(|(name, value)| test[name] = value.clone());
            test
        };
        let first = |items: Vec<Value>, pending: Value| {
            let (there, temp) = (There::new(), TempDir::new());
            let (room, mut reader) = connected(&there, &temp);
            let mut shell = thread("mcp:t1", "running");
            shell["pendingBackgroundTasks"] = pending;
            let mut start = prompt();
            start["startedAt"] = ago(3000).into();
            {
                let mut says = lock(&there.says);
                says.shell = json!({ "projects": [], "threads": [shell] });
                says.chats.insert("mcp:t1".into(), chat("mcp:t1", "running", [vec![start], items].concat()));
            }
            assert_eq!(Ok(true), look(&room, &mut reader));
            only(&room).boosts(time::now()).first.map_or("", |b| b.id)
        };
        // Twice all tests for three minutes, and then it goes on.
        let slow = || vec![edit(1, 900), test(2, 880, 700, json!({ "status": "failed" })), edit(3, 600), test(4, 580, 400, json!({})), edit(5, 300)];
        assert_eq!("needed-tests", first(slow(), json!([])));
        // They passed, and then it reads for eight minutes.
        let read = json!({ "toolName": "Read", "input": { "file_path": "/srv/a.rs" } });
        let look = |n: usize| item(n, "dynamic_tool", 600 - n as i64 * 40, 599 - n as i64 * 40, read.clone());
        let long = |more: Value| [vec![edit(90, 700), test(91, 680, 600, more)], (0..13).map(look).collect()].concat();
        assert_eq!("wrap-up", first(long(json!({})), json!([])));
        assert_eq!("", first(long(json!({ "input": "cargo test | tail" })), json!([])), "T3 Code does not say how that went");
        assert_eq!("", first(long(json!({ "completedAt": ago(680) })), json!([])), "it only began in the background");
        assert_eq!("", first(long(json!({})), json!([{ "kind": "command", "taskId": "b" }])), "it was moved to the background");
    }

    #[test]
    fn a_chat_there_is_a_character_here() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        assert_eq!(Ok(false), look(&room, &mut reader));
        assert!(state(&room).tables.is_empty());
        let tests = |status: &str| json!({ "id": "i2", "type": "command_execution", "status": status, "input": "npm test", "description": "Run the tests", "startedAt": ago(20),
            "completedAt": if status == "running" { Value::Null } else { ago(5).into() } });
        let set = |shell: Value, whole: Value| {
            let mut says = lock(&there.says);
            says.shell = json!({ "projects": [{ "id": "p", "workspaceRoot": "/srv/shop" }], "threads": [shell] });
            says.chats.insert("mcp:t1".into(), whole);
        };
        set(thread("mcp:t1", "running"), chat("mcp:t1", "running", vec![prompt(), tests("running")]));
        assert_eq!(Ok(true), look(&room, &mut reader));
        let one = only(&room);
        assert_eq!((SessionStatus::Working, "npm test", "Make the search faster"), (one.status, &*one.action, &*one.task));
        assert_eq!(("/srv/shop", "/srv/shop/api", "linux-box", "env-far"), (&*one.folder, &*one.cwd, &*one.account_name, &*one.account_id));
        assert_eq!((Some(5000), Some(200_000), "Faster search"), (one.context, one.context_size, &*one.t3_title));
        assert_eq!(Some("t3code://threads/env-far/mcp%3At1".into()), one.t3_link());

        let question = |status: &str| json!({ "id": "i3", "type": "user_input_request", "status": status, "questions": [{ "question": "Red or blue?" }], "startedAt": ago(4), "completedAt": null, "updatedAt": ago(3) });
        set(thread("mcp:t1", "waiting"), chat("mcp:t1", "waiting", vec![prompt(), tests("completed"), question("waiting")]));
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::NeedsYou, only(&room).status);
        let mut again = thread("mcp:t1", "running");
        again["itemCount"] = 4.into();
        set(again, chat("mcp:t1", "running", vec![prompt(), tests("completed"), question("completed")]));
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Working, only(&room).status);

        // T3 Code sends a text only once: here it is with the messages.
        let said = json!({ "id": "i4", "type": "assistant_message", "status": "completed", "text": "", "textOmitted": true, "messageId": "m9", "startedAt": ago(2), "completedAt": ago(2) });
        let end = chat("mcp:t1", "completed", vec![prompt(), tests("completed"), question("completed"), said]);
        set(thread("mcp:t1", "completed"), end.clone());
        assert_eq!(Ok(false), look(&room, &mut reader));
        let one = only(&room);
        assert_eq!((SessionStatus::Finished, "All 12 tests pass."), (one.status, &*one.said));

        // Started again, the helper knows what it has heard already.
        let before = one.completed_at;
        room.save(true).unwrap();
        let again = self::room(&temp);
        look(&again, &mut Reader::new("env-far")).unwrap();
        assert_eq!((SessionStatus::Finished, before), (only(&again).status, only(&again).completed_at));

        let mut settled = thread("mcp:t1", "completed");
        settled["settledOverride"] = "settled".into();
        set(settled, end.clone());
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty());
        set(thread("mcp:t1", "completed"), end);
        look(&room, &mut reader).unwrap();
        assert_eq!(1, state(&room).tables.len(), "brought back there");

        // Deleted there.
        lock(&there.says).shell = json!({ "threads": [], "projects": [] });
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty() && state(&room).sofa.is_empty());
    }

    #[test]
    fn errors_agents_and_side_chats_are_as_at_home() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let agent = |status: &str| json!({ "id": "a1", "type": "subagent", "origin": "provider_native", "status": status, "title": "Check the levels", "startedAt": ago(30), "completedAt": null, "updatedAt": ago(1) });
        let set = |shell: Value, whole: Value| {
            let mut says = lock(&there.says);
            says.shell = json!({ "projects": [], "threads": [shell, { "id": "child", "status": "running", "creationSource": "provider", "lineage": { "relationshipToParent": "subagent", "parentThreadId": "t" } }] });
            says.chats.insert("t".into(), whole);
        };
        set(thread("t", "completed"), chat("t", "completed", vec![prompt(), agent("running")]));
        look(&room, &mut reader).unwrap();
        let one = only(&room);
        assert_eq!((SessionStatus::Working, 1, "Waiting for 1 agent"), (one.status, one.crew_at(time::now()).len(), &*one.activity));
        let mut shell = thread("t", "completed");
        shell["updatedAt"] = ago(0).into();
        shell["itemCount"] = 9.into();
        set(shell, chat("t", "completed", vec![prompt(), agent("completed")]));
        look(&room, &mut reader).unwrap();
        assert_eq!((SessionStatus::Finished, 0), (only(&room).status, only(&room).crew_at(time::now()).len()));

        let mut shell = thread("t", "failed");
        (shell["lastErrorClass"], shell["lastError"], shell["latestRunId"]) = ("usage_limit".into(), "You have hit your limit".into(), "r2".into());
        set(shell, chat("t", "failed", vec![prompt()]));
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Failed, only(&room).status_at(time::now()));
    }

    #[test]
    fn only_new_work_of_claude_comes() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let mut old = thread("old", "completed");
        old["latestRunCompletedAt"] = ago(90_000).into();
        let mut settled = thread("settled", "completed");
        settled["settledOverride"] = "settled".into();
        let mut codex = chat("codex", "running", vec![prompt()]);
        codex["providerThreads"][0]["driver"] = "codex".into();
        {
            let mut says = lock(&there.says);
            says.shell = json!({ "threads": [old, settled, thread("codex", "running"), { "id": "strange" }, 5, null], "archivedThreads": "?" });
            says.chats.insert("codex".into(), codex);
        }
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty());
        lock(&there.says).shell = json!([1, 2]);
        look(&room, &mut reader).unwrap(); // Nonsense harms nobody.
    }

    /// The key stays with the computer that gave it, whoever is at its address later.
    #[test]
    fn a_stranger_never_sees_the_key() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        look(&room, &mut reader).unwrap();
        {
            let mut says = lock(&there.says);
            says.environment = "somebody-else".into();
            says.asked.clear();
        }
        assert!(look(&room, &mut reader).is_err());
        assert!(!room.latest().1.contains(KEY) && !lock(&there.says).asked.iter().any(|a| a.contains(" true ")));
    }

    #[test]
    fn connects_and_forgets() {
        let (there, temp) = (There::new(), TempDir::new());
        let room = room(&temp);
        let link = |text: &str| room.act(RoomAct::Link { text: text.into() });
        assert_eq!(Some(USED_UP), link(&there.link().replace("GOOD", "BAD")));
        assert_eq!(Some(NO_TUNNEL), link("GOODCODE"));
        assert_eq!(Some(NOT_FOUND), link("http://127.0.0.1:1/pair#token=GOODCODE"));
        assert_eq!(None, link(&there.link()));
        assert_eq!(None, link(&there.link()), "a new link for the same computer");
        let start = Instant::now();
        while state(&room).computers.first().is_none_or(|c| c.state != "Connected") {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut chat = chat("t", "running", vec![prompt()]);
        chat["runs"][0]["status"] = "running".into();
        {
            let mut says = lock(&there.says);
            says.shell = json!({ "threads": [thread("t", "running")], "projects": [] });
            says.chats.insert("t".into(), chat);
        }
        while state(&room).tables.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(40));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(1, state(&room).computers.len());
        room.act(RoomAct::Unlink { key: "env-far".into() });
        assert!(state(&room).computers.is_empty() && state(&room).tables.is_empty());
        assert_eq!("[]", std::fs::read_to_string(temp.path("plugin/computers.json")).unwrap());
        room.stop();
    }

    #[test]
    fn says_when_the_link_has_ended() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        lock(&there.says).is_revoked = true;
        assert_eq!(Err(ENDED.into()), look(&room, &mut reader));
    }

    /// The chats and what is in them, all at once.
    fn set(there: &There, all: Vec<(Value, Value)>) {
        let mut says = lock(&there.says);
        says.chats = all.iter().filter(|(_, whole)| !whole.is_null()).map(|(shell, whole)| (string(shell, "id").to_owned(), whole.clone())).collect();
        says.shell = json!({ "projects": [], "threads": all.into_iter().map(|(shell, _)| shell).collect::<Vec<_>>() });
    }

    /// T3 Code was restarted there: the agents and what they asked for are over, and that comes after the end of the turn.
    #[test]
    fn what_ends_after_the_turn_is_no_new_work() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let agent = |status: &str| json!({ "id": "a1", "type": "subagent", "origin": "provider_native", "status": status, "title": "Check the levels", "startedAt": ago(30), "completedAt": if status == "running" { Value::Null } else { ago(1).into() }, "updatedAt": ago(1) });
        let approval = |status: &str| json!({ "id": "q1", "type": "approval_request", "requestKind": "command", "prompt": "npm test", "status": status, "startedAt": ago(1), "completedAt": if status == "waiting" { Value::Null } else { ago(0).into() }, "updatedAt": ago(0) });
        set(&there, vec![(thread("t", "completed"), chat("t", "completed", vec![prompt(), agent("running"), approval("waiting")]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::NeedsYou, only(&room).status);
        let mut shell = thread("t", "completed");
        shell["itemCount"] = 9.into();
        set(&there, vec![(shell, chat("t", "completed", vec![prompt(), agent("cancelled"), approval("cancelled")]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Finished, only(&room).status);
    }

    /// T3 Code keeps a question when it closes, and the person can still answer it.
    #[test]
    fn a_question_outlives_its_turn() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let question = json!({ "id": "i3", "type": "user_input_request", "status": "waiting", "questions": [{ "question": "Red or blue?" }], "startedAt": ago(10), "completedAt": null, "updatedAt": ago(10) });
        let whole = |run: &str| chat("t", run, vec![prompt(), question.clone()]);
        set(&there, vec![(thread("t", "running"), whole("running"))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::NeedsYou, only(&room).status);
        set(&there, vec![(thread("t", "cancelled"), whole("cancelled"))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::NeedsYou, only(&room).status);

        // T3 Code gives the answer as a message, but it is no new task.
        let mut answered = question.clone();
        (answered["status"], answered["completedAt"]) = ("completed".into(), ago(3).into());
        let answer = json!({ "id": "i4", "type": "user_message", "messageId": "async-answer:r1", "status": "completed", "text": "Red or blue?\nBlue", "startedAt": ago(3), "completedAt": ago(3) });
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt(), answered, answer]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!((SessionStatus::Working, "Make the search faster"), (only(&room).status, only(&room).task.as_str()));
    }

    /// Two agents in the background ask for the same command. The person answers one, and their Claude goes on with something else.
    #[test]
    fn one_answer_does_not_hide_the_other_question() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let agent = |id: &str, title: &str| json!({ "id": id, "type": "subagent", "origin": "provider_native", "status": "running", "title": title, "startedAt": ago(30), "completedAt": null, "updatedAt": ago(20) });
        let asks = |id: &str, title: &str, status: &str| json!({ "id": id, "type": "approval_request", "runId": null, "requestKind": "command", "prompt": "npm test", "appName": title, "status": status, "startedAt": ago(15), "completedAt": if status == "waiting" { Value::Null } else { ago(5).into() }, "updatedAt": ago(5) });
        let step = |id: &str| json!({ "id": id, "type": "command_execution", "status": "completed", "input": id, "startedAt": ago(3), "completedAt": ago(2) });
        let mut items = vec![prompt(), agent("a1", "Levels"), agent("a2", "Sounds"), asks("q1", "Levels", "waiting"), asks("q2", "Sounds", "waiting")];
        for (count, first) in ["waiting", "completed", "completed", "completed"].into_iter().enumerate() {
            items[3] = asks("q1", "Levels", first);
            if count > 1 {
                items.push(step(&format!("step {count}")));
            }
            let mut shell = thread("t", "running");
            shell["itemCount"] = count.into();
            set(&there, vec![(shell, chat("t", "running", items.clone()))]);
            look(&room, &mut reader).unwrap();
            assert_eq!((SessionStatus::NeedsYou, 2), (only(&room).status, only(&room).crew_at(time::now()).len()), "{count}");
        }
        items[4] = asks("q2", "Sounds", "completed");
        let mut shell = thread("t", "running");
        shell["itemCount"] = 9.into();
        set(&there, vec![(shell, chat("t", "running", items))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Working, only(&room).status);
    }

    /// The person writes something while the chat waits for a limit: T3 Code keeps that for later.
    #[test]
    fn a_message_for_later_is_no_work() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let mut shell = thread("t", "failed");
        (shell["lastErrorClass"], shell["lastError"]) = ("usage_limit".into(), "You have hit your limit".into());
        set(&there, vec![(shell.clone(), chat("t", "failed", vec![prompt()]))]);
        look(&room, &mut reader).unwrap();
        let later = json!({ "id": "i9", "type": "user_message", "status": "pending", "text": "Then write the docs", "startedAt": ago(0), "completedAt": null, "updatedAt": ago(0) });
        shell["itemCount"] = 4.into();
        set(&there, vec![(shell, chat("t", "failed", vec![prompt(), later]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Failed, only(&room).status_at(time::now()));
    }

    #[test]
    fn a_broken_chat_is_only_its_own_problem() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        // T3 Code cannot give the first one.
        set(&there, vec![(thread("broken", "running"), Value::Null), (thread("good", "running"), chat("good", "running", vec![prompt()]))]);
        assert_eq!(Ok(true), look(&room, &mut reader));
        assert_eq!(Some("good"), only(&room).t3_thread.as_deref());
    }

    fn turn(name: &str, words: &str, seconds: i64) -> Vec<Value> {
        vec![
            json!({ "id": format!("{name}-ask"), "type": "user_message", "status": "completed", "text": words, "startedAt": ago(seconds), "completedAt": ago(seconds) }),
            json!({ "id": format!("{name}-do"), "type": "command_execution", "status": "completed", "input": format!("run {name}"), "startedAt": ago(seconds - 2), "completedAt": ago(seconds - 1) }),
        ]
    }

    #[test]
    fn an_old_chat_that_goes_on_tells_only_its_new_task() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let mut old = thread("t", "completed");
        old["latestRunCompletedAt"] = ago(90_000).into();
        set(&there, vec![(old, chat("t", "completed", turn("a", "Write the parser", 95_000)))]);
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty());
        let all = [turn("a", "Write the parser", 95_000), turn("b", "Fix the login page", 20)].concat();
        set(&there, vec![(thread("t", "running"), chat("t", "running", all))]);
        look(&room, &mut reader).unwrap();
        let one = only(&room);
        assert_eq!(("Fix the login page", "Fix the login page"), (&*one.task, &*one.goal));
    }

    #[test]
    fn who_was_archived_while_nobody_looked_leaves() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        set(&there, vec![(thread("t", "completed"), chat("t", "completed", vec![prompt()]))]);
        look(&room, &mut reader).unwrap();
        only(&room);
        room.save(true).unwrap();
        // The helper is off, and the chat goes into the archive.
        set(&there, vec![]);
        let again = self::room(&temp);
        look(&again, &mut Reader::new("env-far")).unwrap();
        assert!(state(&again).tables.is_empty());
    }

    /// The computer slept over the weekend, and who waited there left the room.
    #[test]
    fn who_was_forgotten_comes_back_whole() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let question = json!({ "id": "i3", "type": "user_input_request", "status": "waiting", "questions": [{ "question": "Red or blue?" }], "startedAt": ago(10), "completedAt": null, "updatedAt": ago(10) });
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt(), question]))]);
        look(&room, &mut reader).unwrap();
        room.forget_computer("env-far");
        reader.chats.values_mut().for_each(|c| c.last -= 2 * DAY);
        look(&room, &mut reader).unwrap();
        look(&room, &mut reader).unwrap();
        let one = only(&room);
        assert_eq!((SessionStatus::NeedsYou, "Make the search faster", "Faster search"), (one.status, &*one.task, &*one.t3_title));
    }

    /// T3 Code can give a chat to another AI, and back.
    #[test]
    fn a_chat_can_go_to_another_ai_and_back() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let step = |driver: &str, status: &str, count: i64| {
            let (mut shell, mut whole) = (thread("t", status), chat("t", status, vec![prompt()]));
            (shell["providerInstanceId"], shell["itemCount"], whole["providerThreads"][0]["driver"]) = (driver.into(), count.into(), driver.into());
            (shell, whole)
        };
        set(&there, vec![step("claudeAgent", "running", 1)]);
        look(&room, &mut reader).unwrap();
        only(&room);
        set(&there, vec![step("codex", "running", 2)]);
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty(), "this one is not of Claude");
        set(&there, vec![step("claudeAgent", "running", 3)]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Working, only(&room).status);
    }

    /// A command in the background is done, so T3 Code wakes Claude up. The person wrote nothing.
    #[test]
    fn plan_mode_comes_with_all_that_happens() {
        let mode = |thread: Value| {
            let projection = json!({ "visibleTurnItems": [{ "item": { "id": "u", "type": "user_message", "messageId": "m", "text": "Look", "startedAt": "2026-12-01T10:00:00Z" } }] });
            events(&thread, &projection).iter().map(|e| e.hook["permission_mode"].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(vec!["plan"], mode(json!({ "id": "t", "interactionMode": "plan" })));
        assert_eq!(vec!["default"], mode(json!({ "id": "t" })), "a short list leaves out the usual one");
    }

    #[test]
    fn a_wake_up_is_work() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        set(&there, vec![(thread("t", "completed"), chat("t", "completed", vec![prompt()]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Finished, only(&room).status);
        let news = json!({ "id": "n1", "type": "notification", "status": "completed", "runId": "r2", "startedAt": ago(0), "completedAt": ago(0) });
        let mut shell = thread("t", "running");
        shell["latestRunId"] = "r2".into();
        set(&there, vec![(shell, chat("t", "running", vec![prompt(), news]))]);
        look(&room, &mut reader).unwrap();
        let one = only(&room);
        assert_eq!((SessionStatus::Working, "Make the search faster"), (one.status, &*one.task));
    }
}
