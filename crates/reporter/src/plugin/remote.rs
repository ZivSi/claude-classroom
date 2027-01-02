//! Chats that T3 Code runs on another computer, such as a Linux server, with whichever AI they have. Nothing of ours is installed there: T3 Code itself tells what they do.
//! The person types its name, and T3 Code there makes a pairing code for us (`ssh.rs`), or they paste one that they have made. It gives us a key that can
//! read chats and write into them, for 30 days, and that the person can take back in T3 Code. We turn each step of a chat into the event that Claude Code would have given to
//! our hook, so all rules about sessions are the same as for the Claudes of this computer.

use super::itself;
use super::room::{lock, Room};
use super::ssh::{self, Ssh, Target};
use crate::files::{read_patiently, write_file};
use crate::guide::{readable, Job, Problem, MAX_ANSWER};
use crate::json::Json;
use crate::t3_api::{self, About, Answer, News, Silent, T3Api};
use crate::waiting::{self, Task};
use crate::{crew, fingerprint, hook_translator, hub_link, local_files, local_name, log, plugin_t3, process};
use classroom_core::room_state::Computer;
use classroom_core::{near, text, time, Aside, SessionReport, Time, DAY, MINUTE, SECOND};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// Asked again and again, so without the old chats and without the fields that have their usual value.
const SHELL: &str = "/api/orchestration/shell?omitOlderSettled=1&compactShell=1";
/// T3 Code tells its own windows with this what changes in the list, as soon as it happens.
const NEWS: &str = "orchestration.subscribeShell";
/// So the chats begin in which a Claude there answers a question about this program. They are never shown.
pub const QUESTION: &str = "classroom-guide-";
const QUESTION_PATIENCE: Duration = Duration::from_secs(40);
/// An answer does not wait longer until its side chat is gone. That goes on meanwhile.
const DELETED_WITHIN: Duration = Duration::from_secs(2);
/// Before each try to delete a side chat. A call that got no answer, such as the one that began it, can still arrive a moment later.
const DELETE_AFTER: [Duration; 3] = [Duration::ZERO, Duration::from_secs(3), Duration::from_secs(10)];
/// No question lasts so long, also when the clocks of two computers differ a little.
const FORGOTTEN: Time = 10 * MINUTE;
const TIDY_AGAIN: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 60 });
/// We look so often whether we are still needed.
const A_BIT: Duration = Duration::from_millis(250);
const FILE: &str = "computers.json";
const MOST: usize = 8;
/// T3 Code's own port, for a link without one.
const USUAL_PORT: u16 = 3773;
/// Whose ports lead to another computer. T3 Code reaches one with SSH through such a port, which is another one after each start.
/// The second one belongs to the Linux in Windows.
const TUNNELS: [&str; 2] = ["ssh", "wslrelay"];
/// How often we ask, if T3 Code does not tell by itself: while somebody works and looks, while nobody works, and while nobody looks.
const SOON: Duration = Duration::from_millis(1000);
const LATER: Duration = Duration::from_millis(2500);
const SELDOM: Duration = Duration::from_secs(5);
/// Whoever does not answer is asked less and less often.
const PATIENCE: Duration = Duration::from_secs(10);
/// So long after a look comes the next one at the earliest, and always after as much time as the look itself took: a weak line is never full of us.
const REST: Duration = Duration::from_millis(100);
/// After so long without a word we ask whether it is still there: while somebody looks, and while nobody does.
const QUIET: [Duration; 2] = [Duration::from_secs(if cfg!(test) { 1 } else { 3 }), Duration::from_secs(if cfg!(test) { 1 } else { 12 })];
/// T3 Code does not tell every small step. Whoever works is looked at again after this time.
const AGAIN: Duration = Duration::from_secs(5);
/// The one whose card is open. If nothing is new, T3 Code answers only that (304).
const AGAIN_IN_VIEW: Duration = Duration::from_secs(2);
/// If T3 Code does not want to tell, or its news end after a moment, we ask as before for so long.
const NO_NEWS: Duration = Duration::from_secs(60);
const A_MOMENT: Duration = Duration::from_secs(10);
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
pub const NOT_FOUND: &str = "That computer was not found. Connect to it in T3 Code first, then try again.";
const USED_UP: &str = "T3 Code did not take this code. It works only once and for a short time, so make a new one.";
const ENCRYPTED: &str = "Links with https do not work here. Connect through SSH in T3 Code, or use an address in your own network.";
const NO_WAY: &str = "T3 Code runs there, but there is no way to it from here. Connect to that computer in T3 Code (Settings, Environments), then try again.";
const THIS_ONE: &str = "This is the T3 Code of this computer. Its Claudes are here already.";
const TOO_MANY: &str = "There are too many computers. Remove one first.";
const NOT_FORGOTTEN: &str = "It is gone here, but the file could not be changed, so it comes back after a restart. Is the disk full?";
/// So long before its key ends, a computer that needs no password is asked for a new one, and this often.
const RENEW_BEFORE: i64 = 5 * DAY;
const RENEW_AGAIN: Duration = Duration::from_secs(6 * 3600);
/// How often somebody looks where the tunnels of T3 Code lead.
const OFFERS_AGAIN: Duration = Duration::from_secs(10);
const NOT_SAVED: &str = "The connection could not be saved. Is the disk full?";
const NOT_NEAR: &str = "This address does not look like your own network. If that computer is in your own network, press Connect once more.";
const NOT_NEAR_NAME: &str = "No computer nearby answers to this name. If it is in your own network, press Connect once more, and your network is asked for it.";

/// A computer that the person has connected, as it is in our file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Link {
    environment: String,
    label: String,
    /// Where it answered last.
    address: String,
    /// The name and port that the person gave. In many networks a computer gets another address now and then.
    place: String,
    key: String,
    until: Time,
    /// The person has said that its address or name belongs to their own network.
    is_confirmed: bool,
    /// As whom and where to log in for a new key. Empty: the person has pasted a code, or needs a password.
    ssh: String,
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
    /// The place that did not look like the own network. The next click means that it is.
    refused: Mutex<Option<((String, u16), Instant)>>,
    /// When all ports of this computer were asked for a tunnel to that one.
    asked_all: Mutex<HashMap<String, Instant>>,
    ssh: Ssh,
    /// When a new key was wanted last, for each computer.
    renewed: Mutex<HashMap<String, Instant>>,
    /// The ways to computers that tell us their news right now, each with its key. Who is there is known as long as that connection stands.
    open: Mutex<HashMap<String, (String, T3Api)>>,
    /// Computers that T3 Code has a tunnel to. The person can connect them with one click.
    offers: Mutex<Offers>,
}

#[derive(Default)]
struct Offers {
    looked: Option<Instant>,
    all: Vec<Offer>,
}

#[derive(Clone, PartialEq)]
struct Offer {
    port: u16,
    target: String,
    /// Empty: nobody has answered there yet, or it is no T3 Code.
    environment: String,
    label: String,
}

/// What the person pasted.
#[derive(Debug, PartialEq)]
struct Pairing {
    /// The name or address of the computer, and the port. None: only a code, so it is behind one of the tunnels.
    place: Option<(String, u16)>,
    code: String,
    /// Only this computer may get the code, and this is how we have logged in there. Both are empty for a code that the person has pasted.
    environment: String,
    ssh: String,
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
        return if is_code(pasted) { Ok(Pairing { place: None, code: pasted.into(), environment: String::new(), ssh: String::new() }) } else { Err(NO_CODE) };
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
        _ if place.parse::<Ipv6Addr>().is_ok() => (place, USUAL_PORT),
        Some((name, port)) if !port.contains(']') => (name, port.parse().map_err(|_| NO_CODE)?),
        _ => (place, USUAL_PORT),
    };
    let name = name.trim_start_matches('[').trim_end_matches(']');
    if name.is_empty() || port == 0 {
        return Err(NO_CODE);
    }
    Ok(Pairing { place: Some((name.into(), port)), code, environment: String::new(), ssh: String::new() })
}

/// Codes of T3 Code are one word of capital letters and digits. None: it is a link, or a code.
fn name_in(typed: &str) -> Option<Target> {
    let has_code = typed.contains("token=") || !typed.trim().starts_with("ssh ") && typed.split_whitespace().count() != 1;
    let looks_like_code = typed.trim().len() >= 8 && typed.trim().bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) || typed.trim().len() > 100;
    if has_code || looks_like_code { None } else { Target::parse(typed) }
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

/// Asks only the local network for a name. `is_sure`: the person has said that this place is in their own network, so its name server is asked too.
fn addresses(name: &str, port: u16, is_sure: bool) -> Result<Vec<SocketAddr>, &'static str> {
    let is_good = |ip: IpAddr| near::is_near(ip) || is_sure && near::is_one_computer(ip);
    if let Ok(address) = name.parse::<IpAddr>() {
        return if is_good(address) { Ok(vec![(address, port).into()]) } else { Err(NOT_NEAR) };
    }
    let mut found = if near::is_near_name(name) { hub_link::look_up(name, port).unwrap_or_default() } else { Vec::new() };
    if found.is_empty() {
        if !is_sure {
            return Err(NOT_NEAR_NAME);
        }
        found = local_name::ask_name_server(name, port);
    }
    Ok(found.into_iter().filter(|a| is_good(a.ip())).take(8).collect())
}

/// All that could be the other end of a tunnel.
fn tunnels() -> Vec<SocketAddr> {
    // Tests must not meet real ones.
    ports_here(if cfg!(test) { Vec::new() } else { process::listeners(&TUNNELS) }, 40)
}

/// Every program here that waits for connections from this computer only. They are asked who they are, and hear nothing else.
fn all_ports() -> Vec<SocketAddr> {
    ports_here(if cfg!(test) { Vec::new() } else { process::listeners(&[]) }, 120)
}

fn ports_here(found: Vec<(u16, i32)>, most: usize) -> Vec<SocketAddr> {
    let mut ports: Vec<u16> = found.into_iter().map(|(port, _)| port).collect();
    ports.sort_unstable();
    ports.dedup();
    ports.into_iter().take(most).map(|port| (Ipv4Addr::LOCALHOST, port).into()).collect()
}

/// Asks all of them at once who they are, because one that is silent must not delay the others. They come in the order in which they answer.
fn who_is_at(addresses: Vec<SocketAddr>, is_confirmed: bool) -> mpsc::Receiver<(SocketAddr, Result<About, String>)> {
    let (send, receive) = mpsc::channel();
    for address in addresses {
        let send = send.clone();
        // Nobody waits any more for whoever comes too late.
        let work = move || drop(send.send((address, T3Api::at(address, "").confirmed(is_confirmed).about())));
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(work);
    }
    receive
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
        Remote { file, links: Mutex::new(Links { all, asked: HashSet::new() }), refused: Mutex::default(), asked_all: Mutex::default(), ssh: Ssh::find(), renewed: Mutex::default(), open: Mutex::default(), offers: Mutex::default() }
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.links).all.is_empty()
    }

    /// For the page, without the keys.
    pub fn list(&self) -> Vec<Computer> {
        let words = |link: &Link, state: State| match state {
            State::Asking => "Connecting...".to_owned(),
            State::Connected if link.until - time::now() < 3 * DAY => "Connected, but its link ends soon. Connect it again.".into(),
            State::Connected => "Connected".into(),
            State::Away => "Does not answer. Is it connected in T3 Code?".into(),
            State::Ended => "Its link has ended. Connect it again.".into(),
            State::Strange => "Its T3 Code has a version that Classroom does not know.".into(),
        };
        let shown = |(link, state): &(Link, State)| Computer {
            id: link.environment.clone(),
            name: link.label.clone(),
            state: words(link, *state),
            fine: *state == State::Connected && link.until - time::now() >= 3 * DAY || *state == State::Asking,
            away: !matches!(state, State::Connected | State::Asking),
            offer: String::new(),
        };
        let mut all: Vec<Computer> = lock(&self.links).all.iter().map(shown).collect();
        for offer in lock(&self.offers).all.iter().filter(|o| !o.environment.is_empty()) {
            if all.iter().all(|c| c.id != offer.environment) {
                all.push(Computer { id: offer.environment.clone(), name: offer.label.clone(), state: "T3 Code is connected to it.".into(), fine: true, offer: offer.target.clone(), ..Computer::default() });
            }
        }
        all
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

    /// At its last address, or else at another tunnel or where its name leads now. Also how far its clock is behind ours.
    fn reach(&self, link: &Link) -> Result<(T3Api, i64), String> {
        let last = link.address.parse::<SocketAddr>().ok();
        let mut problem = String::from(NOT_FOUND);
        let mut find = |addresses: Vec<SocketAddr>| {
            for (address, about) in who_is_at(addresses, link.is_confirmed) {
                match about {
                    Ok(about) if about.environment == link.environment => return Some((address, about)),
                    Err(e) if e == t3_api::OTHER_VERSION => problem = e,
                    _ => {}
                }
            }
            None
        };
        let mut found = find(last.into_iter().collect());
        if found.is_none() {
            let named = link.place.rsplit_once(':').and_then(|(name, port)| addresses(name, port.parse().ok()?, link.is_confirmed).ok());
            found = find(tunnels().into_iter().chain(named.unwrap_or_default()).filter(|a| Some(*a) != last).collect());
            // Seldom: that asks many programs.
            if found.is_none() && last.is_some_and(|a| a.ip().is_loopback()) {
                let mut asked = lock(&self.asked_all);
                if asked.get(&link.environment).is_none_or(|at| at.elapsed() >= NO_NEWS) {
                    asked.insert(link.environment.clone(), Instant::now());
                    drop(asked);
                    found = find(all_ports());
                }
            }
            if let Some((address, _)) = &found {
                self.change(&link.environment, |l| l.address = address.to_string());
            }
        }
        found.map(|(address, about)| (T3Api::at(address, &link.key).confirmed(link.is_confirmed).speaking(about.is_old), about.clock)).ok_or(problem)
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

    /// Connects a computer by its name, or with a link or code that the person has made. The error is for the person.
    pub fn link(&self, typed: &str, user: &str, password: &str) -> Result<(), &'static str> {
        if let Some(target) = name_in(typed) {
            return self.link_by_name(&target.with_user(user).ok_or(ssh::WRONG_LOGIN)?, password, false);
        }
        let result = self.link_with(&read_pairing(typed)?, false);
        // A computer can have a name that looks like a code.
        match Target::parse(typed).and_then(|target| target.with_user(user)).filter(|t| result == Err(NO_TUNNEL) && addresses(&t.host, USUAL_PORT, false).is_ok_and(|a| !a.is_empty())) {
            Some(target) => self.link_by_name(&target, password, false),
            None => result,
        }
    }

    /// T3 Code there makes the code. `is_known`: the person has connected it before.
    fn link_by_name(&self, target: &Target, password: &str, is_known: bool) -> Result<(), &'static str> {
        let mut target = target.clone();
        let known = self.ssh.look_up(&target)?;
        let place = (known.host.clone(), target.port.unwrap_or(USUAL_PORT));
        let is_sure = is_known || self.is_sure(&place);
        let near = match addresses(&known.host, place.1, is_sure) {
            Ok(near) => near,
            // One word is a name of the own network, and ssh may know it although nobody has answered us.
            Err(_) if near::is_near_name(&known.host) => Vec::new(),
            Err(why) => {
                *lock(&self.refused) = Some((place, Instant::now()));
                return Err(why);
            }
        };
        // People also type the port that T3 Code shows. ssh has another one.
        if target.port.is_some() && who_is_at(near.clone(), is_sure).into_iter().any(|(_, about)| about.is_ok()) {
            target.port = None;
        }
        let address = near.first().map(|a| a.ip().to_string());
        let mut paired = self.ssh.pair(&target, &known, address.clone(), password);
        if target.port.is_some() && matches!(paired, Err((ssh::NO_LOGIN | ssh::NOBODY, _))) {
            target.port = None;
            paired = self.ssh.pair(&target, &known, address, password);
        }
        let paired = paired.map_err(|(why, said)| {
            self.log(&format!("ssh: {said}"));
            why
        })?;
        if paired.environment == own_environment() {
            return Err(THIS_ONE);
        }
        let ssh = if password.is_empty() { target.text() } else { String::new() };
        let pairing = Pairing { place: Some((known.host, paired.port)), code: paired.code, environment: paired.environment, ssh };
        // The person has logged in there, so now the name server of the own network may be asked for that one word.
        let is_sure = is_sure || near.is_empty();
        self.link_with(&pairing, is_sure).map_err(|why| if why == NOT_FOUND { NO_WAY } else { why })
    }

    fn log(&self, words: &str) {
        if let Some(state_dir) = self.file.parent().and_then(std::path::Path::parent) {
            log(state_dir, &format!("plugin: {words}"));
        }
    }

    /// Computers whose key ends soon and that let us in without a password get a new one. Whoever was taken away in T3 Code stays away.
    fn renew(room: &Arc<Room>) {
        let remote = room.remote();
        let is_due = |(link, state): &&(Link, State)| *state == State::Connected && !link.ssh.is_empty() && link.until - time::now() < RENEW_BEFORE;
        let due: Vec<Link> = lock(&remote.links).all.iter().filter(is_due).map(|(link, _)| link.clone()).collect();
        for link in due {
            let mut renewed = lock(&remote.renewed);
            if renewed.get(&link.environment).is_some_and(|at| at.elapsed() < RENEW_AGAIN) {
                continue;
            }
            renewed.insert(link.environment.clone(), Instant::now());
            drop(renewed);
            let room = room.clone();
            let work = move || {
                if let Some(target) = Target::parse(&link.ssh) {
                    if let Err(why) = room.remote().link_by_name(&target, "", true) {
                        room.remote().log(&format!("{}: no new key: {why}", link.label));
                    }
                }
            };
            let _ = std::thread::Builder::new().stack_size(1 << 20).spawn(work);
        }
    }

    /// Looks where the tunnels of T3 Code lead. Returns whether the page has to hear about it. Each one is asked only once who it is.
    pub fn look_for_offers(&self) -> bool {
        let mut offers = lock(&self.offers);
        if cfg!(test) || offers.looked.is_some_and(|at| at.elapsed() < OFFERS_AGAIN) {
            return false;
        }
        offers.looked = Some(Instant::now());
        let old = offers.all.clone();
        drop(offers);
        let own = own_environment();
        let mut all = Vec::new();
        for (port, id) in process::listeners(&["ssh"]).into_iter().take(40) {
            let Some(target) = Target::of_tunnel(&process::words_of(id)).map(|t| t.text()) else { continue };
            let known = old.iter().find(|o| o.port == port && o.target == target && !o.environment.is_empty()).cloned();
            all.push(known.unwrap_or_else(|| {
                let about = who_is_at(vec![(Ipv4Addr::LOCALHOST, port).into()], false).into_iter().find_map(|(_, about)| about.ok()).filter(|a| a.environment != own);
                let (environment, label) = about.map_or_else(Default::default, |a| (a.environment, a.label));
                let label = if label.is_empty() { target.clone() } else { label };
                Offer { port, target, environment, label }
            }));
        }
        let is_new = all != old;
        lock(&self.offers).all = all;
        is_new
    }

    fn link_with(&self, pairing: &Pairing, is_known: bool) -> Result<(), &'static str> {
        let is_sure = is_known || pairing.place.as_ref().is_some_and(|place| self.is_sure(place));
        let (places, refusal) = match pairing.place.as_ref().map(|(name, port)| addresses(name, *port, is_sure)) {
            Some(Ok(places)) => (places, None),
            Some(Err(why)) => (Vec::new(), Some(why)),
            None => (Vec::new(), None),
        };
        // An address of the other computer itself, such as 127.0.0.1 there, leads nowhere from here, but a tunnel can.
        let needs_tunnel = places.iter().all(|a| a.ip().is_loopback());
        let nobody = if pairing.place.is_some() { NOT_FOUND } else { NO_TUNNEL };
        let mut problem = nobody;
        let mut seen = HashSet::from([own_environment()]);
        let mut asked = Vec::new();
        for round in 0..3 {
            let places = match round {
                0 => places.clone(),
                1 => tunnels(),
                // Some tunnels belong to another program than ssh.
                _ if needs_tunnel && problem == nobody => all_ports(),
                _ => break,
            };
            let places: Vec<SocketAddr> = places.into_iter().filter(|a| !asked.contains(a)).collect();
            asked.extend(&places);
            if self.link_at(pairing, places, is_sure && round == 0, &mut seen, &mut problem)? {
                *lock(&self.refused) = None;
                return Ok(());
            }
        }
        if let (Some(_), Some(place)) = (refusal, pairing.place.clone()) {
            *lock(&self.refused) = Some((place, Instant::now()));
        }
        let problem = refusal.unwrap_or(problem);
        self.log(&format!("a computer was not connected, {} places were asked: {problem}", asked.len()));
        Err(problem)
    }

    /// The person was told what is strange about this place, and wants it all the same. Or this was so for the link before.
    fn is_sure(&self, place: &(String, u16)) -> bool {
        // The second half of a double click is no answer.
        let is_answer = |at: &Instant| (Duration::from_millis(700)..Duration::from_secs(600)).contains(&at.elapsed());
        let (name, port) = place;
        let is_known = |l: &Link| l.is_confirmed && (l.place == format!("{name}:{port}") || name.parse().is_ok_and(|ip: IpAddr| l.address == SocketAddr::from((ip, *port)).to_string()));
        lock(&self.refused).as_ref().is_some_and(|(refused, at)| refused == place && is_answer(at)) || lock(&self.links).all.iter().any(|(l, _)| is_known(l))
    }

    /// Tries the code with everybody at these places who is a T3 Code. True: it is connected now.
    fn link_at(&self, pairing: &Pairing, places: Vec<SocketAddr>, is_confirmed: bool, seen: &mut HashSet<String>, problem: &mut &'static str) -> Result<bool, &'static str> {
        let is_first = seen.len() == 1 && pairing.place.is_some();
        let mut answers: Vec<_> = who_is_at(places.clone(), is_confirmed).into_iter().collect();
        answers.sort_by_key(|(address, _)| places.iter().position(|p| p == address));
        for (address, about) in answers {
            let about = match about {
                Ok(about) => about,
                Err(e) if e == t3_api::OTHER_VERSION => {
                    *problem = "The T3 Code there has another version. Update T3 Code on both computers.";
                    continue;
                }
                Err(_) => continue,
            };
            // The same computer can answer at several addresses, and a code works only once. Our own one is no other computer.
            if !seen.insert(about.environment.clone()) {
                if is_first && about.environment == own_environment() && [NOT_FOUND, NO_TUNNEL].contains(problem) {
                    *problem = THIS_ONE;
                }
                continue;
            }
            if !pairing.environment.is_empty() && about.environment != pairing.environment {
                continue;
            }
            // Before the code is used up.
            let is_new = |links: &Links| links.all.iter().all(|(l, _)| l.environment != about.environment);
            if Some(&*lock(&self.links)).is_some_and(|links| links.all.len() >= MOST && is_new(links)) {
                return Err(TOO_MANY);
            }
            let api = T3Api::at(address, "").confirmed(is_confirmed).speaking(about.is_old);
            let Ok(Some((key, seconds))) = api.exchange(&pairing.code) else {
                *problem = USED_UP;
                continue;
            };
            let label = if about.label.is_empty() { "Other computer".into() } else { about.label };
            let until = time::now() + seconds.clamp(0, 400 * 86_400) * SECOND;
            let place = pairing.place.as_ref().filter(|(name, _)| name.parse::<IpAddr>().is_err()).map(|(name, port)| format!("{name}:{port}"));
            let link = Link { environment: about.environment, label, address: address.to_string(), place: place.unwrap_or_default(), key, until, is_confirmed, ssh: pairing.ssh.clone() };
            let mut links = lock(&self.links);
            links.all.retain(|(l, _)| l.environment != link.environment);
            if links.all.len() >= MOST {
                return Err(TOO_MANY);
            }
            links.all.push((link, State::Asking));
            return self.save(&links).map(|()| true).map_err(|_| NOT_SAVED);
        }
        Ok(false)
    }

    /// A question about the program itself, for a Claude there, or else for the AI that has worked there last. Its chat is gone again afterwards. None: nobody there can be asked.
    pub fn answer(&self, text: &str, job: &Job, is_wanted: &dyn Fn() -> bool) -> Option<Result<String, Problem>> {
        let links: Vec<Link> = lock(&self.links).all.iter().filter(|(_, state)| *state == State::Connected).map(|(link, _)| link.clone()).collect();
        links.iter().find_map(|link| {
            let (api, _) = self.reach(link).ok()?;
            let shell = ask(&api, SHELL).ok()?;
            // Who has worked last can work now.
            let is_claude = |thread: &Value| ["claude", "opus", "sonnet", "haiku", "fable"].iter().any(|name| string(&thread["modelSelection"], "model").starts_with(name));
            let latest = |of_claude: bool| list(&shell, "threads").iter().filter(|t| is_claude(t) == of_claude).max_by_key(|thread| moment(thread, "updatedAt"));
            let last = latest(true).or_else(|| latest(false))?;
            // Another AI only knows its own models.
            let model = if is_claude(last) { job.model } else { string(&last["modelSelection"], "model") };
            let thread = format!("{QUESTION}{}", plugin_t3::new_id());
            let open = Open::new();
            let started = plugin_t3::start_question(&api, &thread, string(last, "projectId"), string(&last["modelSelection"], "instanceId"), (text, model));
            let answer = started.map_err(Problem::Other).and_then(|()| wait_for_answer(&api, &thread, Instant::now() + QUESTION_PATIENCE, is_wanted));
            delete_side(&api, &thread, open);
            Some(answer)
        })
    }

    /// See the function of this name.
    pub fn ask_itself(&self, environment: &str, thread: &str, text: &str, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
        let link = self.find(environment).ok_or(Problem::Left)?;
        let known = lock(&self.open).get(environment).filter(|(key, _)| *key == link.key).map(|(_, api)| api.clone());
        let api = known.map_or_else(|| self.reach(&link).map(|(api, _)| api), Ok).map_err(Problem::Other)?;
        ask_itself(&api, thread, text, is_wanted)
    }

    /// Notes the way to a computer while that one tells us its news.
    fn keep(&self, link: &Link, way: Option<&Way>) {
        let mut open = lock(&self.open);
        match way.filter(|way| way.news.is_some()) {
            Some(way) => drop(open.insert(link.environment.clone(), (link.key.clone(), way.api.clone()))),
            None => drop(open.remove(&link.environment)),
        }
    }

    /// Forgets a computer and its key. The error is for the person.
    pub fn unlink(&self, environment: &str) -> Result<(), &'static str> {
        let mut links = lock(&self.links);
        links.all.retain(|(l, _)| l.environment != environment);
        self.save(&links).map_err(|_| NOT_FORGOTTEN)
    }

    /// A thread for each computer that has none yet. It ends when the person removes the computer.
    pub fn follow(room: &Arc<Room>) {
        Remote::renew(room);
        let remote = room.remote();
        let mut links = lock(&remote.links);
        let new: Vec<String> = links.all.iter().map(|(l, _)| l.environment.clone()).filter(|e| !links.asked.contains(e)).collect();
        for environment in new {
            let (room, mine) = (room.clone(), environment.clone());
            let work = move || {
                Reader::new(&mine).run(&room);
                lock(&room.remote().open).remove(&mine);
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
    /// The agents that work, with their names, and when the room heard that last.
    agents: Vec<(String, String)>,
    agents_at: Time,
    is_away: bool,
    title: String,
    /// The latest prompt, and the name that Claude's own words gave to that task.
    task: (String, String),
    /// When T3 Code could not give it.
    failed: Option<Instant>,
    /// So often in a row the line broke while T3 Code gave it. Once is chance.
    broke: u8,
    /// When we looked closely last, and the mark of that answer.
    looked: Option<Instant>,
    answer: String,
    /// The commands in the background that the room has heard of.
    jobs: Vec<String>,
    /// The id of the latest message of Claude that the room has heard.
    heard: String,
}

/// An agent of Claude Code there. T3 Code has a chat for it, which tells its steps and belongs to nobody at a table.
struct Aide {
    /// The chat of its Claude.
    parent: String,
    id: String,
    name: String,
    mark: String,
    answer: String,
    /// The steps and the messages that the room has heard of.
    told: HashSet<String>,
    looked: Option<Instant>,
    /// T3 Code cannot give it. Its start and its end are still told.
    is_closed: bool,
}

/// Asks one computer again and again.
struct Reader {
    environment: String,
    chats: HashMap<String, Chat>,
    /// Those that work, by the id of their own chat.
    aides: HashMap<String, Aide>,
    /// The number of the last change there.
    sequence: Value,
    /// So far its clock is behind ours. Each answer says it again: either clock can be corrected at any time.
    clock: i64,
    /// T3 Code tells by itself what happens.
    has_news: bool,
    /// Not before this time we ask for its news again.
    no_news_until: Option<Instant>,
    /// When it last looked for forgotten side chats.
    tidied: Option<Instant>,
}

/// The way to a computer that answers.
struct Way {
    api: T3Api,
    clock: i64,
    /// What T3 Code tells by itself, and since when.
    news: Option<(News, Instant)>,
    /// The list as it is now, if there are news.
    shell: Value,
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

pub fn string<'a>(from: &'a Value, name: &str) -> &'a str {
    from[name].as_str().unwrap_or_default()
}

fn moment(from: &Value, name: &str) -> Option<Time> {
    from[name].as_str().and_then(time::parse)
}

pub fn list<'a>(from: &'a Value, name: &str) -> &'a [Value] {
    from[name].as_array().map_or(&[], Vec::as_slice)
}

pub fn is_busy(status: &str) -> bool {
    matches!(status, "preparing" | "queued" | "starting" | "running" | "waiting")
}

/// Whoever waits for an answer does not.
fn takes_steps(thread: &Value) -> bool {
    is_busy(string(thread, "status")) && thread["pendingRuntimeRequest"].is_null()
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
        Reader { environment: environment.into(), chats: HashMap::new(), aides: HashMap::new(), sequence: Value::Null, clock: 0, has_news: false, no_news_until: None, tidied: None }
    }

    fn run(&mut self, room: &Room) {
        let remote = room.remote();
        let mut way: Option<Way> = None;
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
            let found = way.take().map_or_else(|| remote.reach(&link).map(|(api, clock)| Way { api, clock, news: None, shell: Value::Null }), Ok);
            let start = Instant::now();
            let asked = found.and_then(|mut found| self.go_on(room, &link, &mut found).map(|busy| (found, busy)));
            let took = start.elapsed();
            let (state, problem, wait) = match asked {
                Ok((found, busy)) => {
                    way = Some(found);
                    failures = 0;
                    let wait = if room.viewers() == 0 { SELDOM } else if busy { SOON } else { LATER };
                    (State::Connected, String::new(), wait)
                }
                Err(e) => {
                    let wait = (SOON * (1 << failures)).min(if room.viewers() > 0 { SELDOM } else { PATIENCE });
                    failures = (failures + 1).min(8);
                    let state = if e == ENDED { State::Ended } else if e == t3_api::OTHER_VERSION { State::Strange } else { State::Away };
                    (state, e, wait)
                }
            };
            remote.keep(&link, way.as_ref());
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
            let was_alone = room.viewers() == 0;
            let goes_on = || !room.is_stopping() && remote.find(&self.environment).is_some_and(|l| l.key == link.key);
            // Somebody has just opened the page.
            let is_awaited = || was_alone && room.viewers() > 0;
            if let Some((shell, (news, since))) = way.as_mut().and_then(|way| Some((&mut way.shell, way.news.as_mut()?))) {
                let rest = took.max(if was_alone { LATER } else { REST }).min(SELDOM);
                let mut end = None;
                while start.elapsed() < wait.max(rest) && goes_on() && !is_awaited() {
                    match news.wait(A_BIT, QUIET[usize::from(was_alone)]) {
                        Ok(values) if values.is_empty() => {}
                        Ok(values) => {
                            if !values.iter().all(|value| take_in(shell, value)) {
                                *shell = Value::Null;
                            }
                            // More can come at the same time. The first word after silence is heard at once.
                            while start.elapsed() < rest && !is_awaited() && !room.is_stopping() {
                                std::thread::sleep(rest.saturating_sub(start.elapsed()).min(A_BIT));
                            }
                            break;
                        }
                        Err(why) => {
                            end = Some(why);
                            break;
                        }
                    }
                }
                if let Some(why) = end {
                    if why == Silent::Lost && remote.set_state(&self.environment, State::Away) {
                        room.tell_page();
                    }
                    if matches!(why, Silent::Refused(_)) || since.elapsed() < A_MOMENT {
                        self.no_news_until = Some(Instant::now() + NO_NEWS);
                    }
                    way = None; // First see who is there now.
                    remote.keep(&link, None);
                }
                continue;
            }
            while start.elapsed() < wait && goes_on() && !is_awaited() {
                std::thread::sleep(A_BIT.min(wait));
            }
        }
        if !room.is_stopping() {
            room.forget_computer(&self.environment);
        }
    }

    /// Reads what has changed, and lets T3 Code tell what changes from now on. Returns whether somebody works there.
    fn go_on(&mut self, room: &Room, link: &Link, way: &mut Way) -> Result<bool, String> {
        if way.news.is_some() && !way.shell.is_null() {
            self.has_news = true;
            return self.look_over(room, link, &way.api, &way.shell);
        }
        (way.news, self.has_news) = (None, false);
        way.shell = self.list(&way.api, way.clock)?;
        let busy = self.look_over(room, link, &way.api, &way.shell)?;
        if self.no_news_until.is_none_or(|at| Instant::now() >= at) {
            // It begins with all that has happened since we got the list.
            match way.shell["snapshotSequence"].as_i64().map(|from| way.api.follow(NEWS, from_there(from, &way.shell))) {
                Some(Ok(news)) => way.news = Some((news, Instant::now())),
                _ => self.no_news_until = Some(Instant::now() + NO_NEWS),
            }
        }
        Ok(busy)
    }

    /// Reads what has changed. Returns whether somebody works there.
    #[cfg(test)]
    fn look(&mut self, room: &Room, link: &Link, api: &T3Api, clock: i64) -> Result<bool, String> {
        let shell = self.list(api, clock)?;
        self.look_over(room, link, api, &shell)
    }

    fn list(&mut self, api: &T3Api, clock: i64) -> Result<Value, String> {
        let (mut shell, now) = read(api.get(SHELL, "")?)?;
        fill_in(&mut shell);
        self.clock = now.unwrap_or(clock);
        Ok(shell)
    }

    fn look_over(&mut self, room: &Room, link: &Link, api: &T3Api, shell: &Value) -> Result<bool, String> {
        let mut all: Vec<&Value> = list(shell, "threads").iter().chain(list(shell, "archivedThreads")).collect();
        let is_at_work = |t: &Value| is_busy(string(t, "status"));
        // There can be many after a long time. Those who need the person or work are seen first.
        all.sort_by_key(|t| (t["pendingRuntimeRequest"].is_null(), !is_at_work(t)));
        let busy = all.iter().any(|t| is_at_work(t));
        if !shell["threads"].is_array() {
            return Ok(false); // Not a list without chats: nobody has to leave.
        }
        let sequence = json!([shell["eventLogId"], shell["snapshotSequence"]]);
        let is_news = shell["snapshotSequence"].is_null() || sequence != self.sequence;
        let watches = self.has_news && room.viewers() > 0;
        let mut is_complete = true;
        for thread in &all {
            let id = string(thread, "id");
            let is_due = |id: &str, looked: Option<Instant>| looked.is_none_or(|at| at.elapsed() >= self.again(room, id));
            let is_aide_due = || self.aides.get(id).is_some_and(|aide| is_due(&aide.parent, aide.looked));
            if !is_news && !(watches && takes_steps(thread) && (self.chats.get(id).is_some_and(|chat| chat.is_shown && is_due(id, chat.looked)) || is_aide_due())) {
                continue;
            }
            let Err(problem) = self.look_at(room, link, api, thread, shell) else { continue };
            // Without the computer or the key, nobody else can be asked either.
            if problem == ENDED || problem.starts_with(t3_api::NOT_REACHED) {
                return Err(problem);
            }
            is_complete = false;
        }
        if is_news {
            // Archived, deleted or settled long ago, perhaps while this program was off.
            let there: HashSet<&str> = all.iter().map(|t| string(t, "id")).collect();
            for id in room.chats_of(&self.environment).into_iter().filter(|id| !there.contains(id.as_str())) {
                room.apply(&hidden(link, &id, true, true));
                self.chats.remove(&id);
            }
            self.sequence = if is_complete { sequence } else { Value::Null };
        }
        // A forgotten side chat gets old without any news.
        if is_news || self.tidied.is_none_or(|at| at.elapsed() >= TIDY_AGAIN) {
            self.tidied = Some(Instant::now());
            tidy_up(api, shell);
        }
        for thread in all.into_iter().filter(|t| is_at_work(t)) {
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
        // An agent is only told at its start and at its end, and the room gives up those who say nothing for half an hour.
        for chat in self.chats.iter_mut().filter(|(_, c)| c.is_shown && !c.is_away && !c.agents.is_empty() && time::now() - c.agents_at > STILL_THERE) {
            let (id, chat) = chat;
            chat.agents_at = time::now();
            chat.last = chat.agents_at.max(chat.last + 1);
            for (agent, name) in &chat.agents {
                room.apply(&SessionReport { sent_at: chat.last, agent: Some(agent.clone()), agent_name: Some(name.clone()), ..about(link, id) });
            }
        }
        Ok(busy)
    }

    /// How soon it looks again at a chat that takes steps.
    fn again(&self, room: &Room, id: &str) -> Duration {
        if room.is_viewed(&session_id(&self.environment, id)) { AGAIN_IN_VIEW } else { AGAIN }
    }

    fn look_at(&mut self, room: &Room, link: &Link, api: &T3Api, thread: &Value, shell: &Value) -> Result<(), String> {
        let (id, lineage) = (string(thread, "id"), &thread["lineage"]);
        // The agents that Claude Code itself starts have a chat there too. They belong to their Claude, as at home.
        let is_agent = lineage["relationshipToParent"] == "subagent";
        if id.is_empty() || id.starts_with(QUESTION) {
            return Ok(());
        }
        if is_agent && thread["creationSource"] == "provider" {
            return self.look_at_aide(room, link, api, thread);
        }
        let archived = !thread["archivedAt"].is_null() || !thread["deletedAt"].is_null();
        let is_away = archived || thread["settledOverride"] == "settled";
        let key = session_id(&self.environment, id);
        let known = room.last_word(&key);
        let again = self.again(room, id);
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
        let is_old = !is_busy(status) && touched.is_none_or(|at| time::now() - at - self.clock > DAY);
        if !chat.is_shown && (is_away || is_old) {
            return Ok(());
        }
        let title = text::clean(string(thread, "title"), 200);
        if chat.is_shown && chat.title != title {
            chat.title.clone_from(&title);
            room.apply(&SessionReport { sent_at: time::now(), t3_title: Some(title.clone()), if_working: true, ..about(link, id) });
        }
        let mark = ["updatedAt", "status", "latestRunId", "itemCount", "pendingRuntimeRequest", "runningSubagentCount", "hasActionableProposedPlan", "pendingBackgroundTasks"].map(|name| thread[name].to_string()).concat();
        let is_due = self.has_news && takes_steps(thread) && chat.looked.is_some_and(|at| at.elapsed() >= again);
        if chat.mark == mark && !is_due {
            return Ok(());
        }
        if chat.failed.is_some_and(|at| at.elapsed() < LEAVE_ALONE) {
            return Err("One chat cannot be read.".into());
        }
        let answer = api.get(&bounded(id), if chat.mark == mark { &chat.answer } else { "" }).and_then(|answer| match answer.status {
            304 => Ok(None),
            _ => Ok(Some((answer.mark.clone(), read(answer)?))),
        });
        let found = answer.inspect_err(|e| {
            // If nobody is there at all, that is not because of this chat. But if it happens with this one each time, the others go on.
            chat.broke = if e.starts_with(t3_api::NOT_REACHED) { chat.broke + 1 } else { 2 };
            if chat.broke > 1 {
                (chat.failed, chat.broke) = (Some(Instant::now()), 0);
            }
        })?;
        (chat.mark, chat.failed, chat.broke, chat.looked) = (mark, None, 0, Some(Instant::now()));
        let Some((answer, (whole, clock))) = found else { return Ok(()) };
        chat.answer = answer;
        self.clock = clock.unwrap_or(self.clock);
        let projection = &whole["projection"];
        let mut events = events(thread, projection);
        chat.agents = open_agents(&events);
        events.iter_mut().for_each(|e| e.at = (e.at + self.clock).min(time::now()));
        put_in_order(&mut events);
        if is_new {
            // What the room knows already, or what belongs to earlier tasks.
            let latest = || events.iter().rposition(|e| e.kind == Kind::Prompt).unwrap_or(0);
            let (from, last, is_over) = known.map_or_else(|| (latest(), Time::MAX, true), |(last, _, is_over)| (events.len(), last, is_over));
            let is_told = |e: &Event| e.at <= last && (is_over || e.kind != Kind::End);
            chat.told.extend(events.iter().take(from).filter(|e| is_told(e)).map(|e| e.name.clone()));
        }
        let news = aides(id, projection, &chat.told);
        only_news(&mut events, &mut chat.told);
        let facts = facts(thread, projection, shell);
        let parent = lineage["parentThreadId"].as_str().filter(|_| is_agent || lineage["workflowStep"] == true || id.starts_with(Aside::THREAD));
        let mut last = chat.last;
        let mut reports = Vec::new();
        let mut asks = Vec::new();
        for event in events {
            let hook = event.hook.to_string();
            let Some(report) = Json::parse(&hook).ok().and_then(|hook| hook_translator::translate(&hook, event.at, &link.label, true)) else { continue };
            last = event.at.max(last + 1);
            let is_agents = report.agent.as_deref().is_some_and(|a| !a.is_empty());
            let mut report = SessionReport { sent_at: last, session_id: key.clone(), rank: 0, t3_parent: parent.map(str::to_owned), t3_title: Some(title.clone()), steers: event.hook["steers"] == true, ..report };
            let place = about(link, id);
            (report.account_id, report.account_name, report.t3_environment, report.t3_thread) = (place.account_id, place.account_name, place.t3_environment, place.t3_thread);
            if is_agents {
                let (of, status) = (|name| string(&event.hook, name), &event.hook["status"]);
                crew::add_told(&mut report, &crew::Told { name: of("title"), prompt: of("prompt"), said: of("last_assistant_message"), failed: status == "failed", stopped: is_stopped(status) });
            } else {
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
            if known.is_none() && !chat.is_shown && reports.is_empty() && asks.is_empty() && report.task.is_none() {
                report.task = Some(title.clone()).filter(|t| !t.is_empty());
                report.not_typed = true; // The rest of the report is about something else, such as what Claude wrote.
            }
            if event.kind == Kind::Asks { asks.push(report) } else { reports.push(report) }
        }
        chat.last = last;
        chat.is_shown |= !reports.is_empty() || !asks.is_empty();
        chat.title = title;
        reports.iter().for_each(|report| room.apply(report));
        if let Some(task) = named_task(thread, projection).filter(|task| chat.is_shown && chat.task != *task) {
            room.apply(&SessionReport { sent_at: time::now(), task_name: Some(task.1.clone()), if_working: true, ..about(link, id) });
            chat.task = task;
        }
        // In between, nobody else tells what it writes.
        let words = if is_busy(string(thread, "status")) { words_of_turn(thread, projection) } else { Vec::new() };
        let heard = words.iter().position(|(id, _)| *id == chat.heard);
        let from = heard.map_or(words.len().saturating_sub(HEARD), |at| at + 1);
        let thread_id = id;
        // Its steps stand in the first message of all.
        for todo in words.iter().take(from).filter(|_| heard.is_none() && chat.is_shown).filter_map(|(_, said)| hook_translator::sort_out(said).todo) {
            chat.last += 1;
            room.apply(&SessionReport { sent_at: chat.last, todo: Some(todo), if_working: true, ..about(link, thread_id) });
        }
        for (id, said) in words.into_iter().skip(from).filter(|_| chat.is_shown) {
            chat.last += 1;
            let sorted = hook_translator::sort_out(said);
            room.apply(&SessionReport { sent_at: chat.last, said: hook_translator::in_short(&sorted.said), doubt: classroom_core::doubt(&sorted.said), tip: sorted.tip, todo: sorted.todo, blocker: sorted.blocker,
                if_working: true, ..about(link, thread_id) });
            id.clone_into(&mut chat.heard);
        }
        // Whoever asks does not work, and then its last words would come too late.
        let later = if chat.last > last { chat.last + 1 - last + asks.len() as i64 } else { 0 };
        for ask in asks {
            chat.last = chat.last.max(ask.sent_at + later);
            room.apply(&SessionReport { sent_at: ask.sent_at + later, ..ask });
        }
        // The end of a turn tells them too.
        let jobs: Vec<classroom_core::Job> = tasks(thread, projection).iter().map(|t| t.job(time::now())).collect();
        let ids: Vec<String> = jobs.iter().map(|j| j.id.clone()).collect();
        if chat.is_shown && is_busy(string(thread, "status")) && chat.jobs != ids {
            chat.last += 1;
            room.apply(&SessionReport { sent_at: chat.last, jobs: Some(jobs), if_working: true, ..about(link, thread_id) });
        }
        chat.jobs = ids;
        self.aides.retain(|child, aide| aide.parent != id || !is_away && news.contains_key(child));
        for (child, aide) in news.into_iter().filter(|_| !is_away && self.chats.get(id).is_some_and(|chat| chat.is_shown)) {
            self.aides.entry(child).or_insert(aide);
        }
        if is_away {
            room.apply(&hidden(link, id, true, archived));
        }
        Ok(())
    }

    /// What an agent does, for its own card. Its Claude is as it was.
    fn look_at_aide(&mut self, room: &Room, link: &Link, api: &T3Api, thread: &Value) -> Result<(), String> {
        let id = string(thread, "id");
        let Some(again) = self.aides.get(id).map(|aide| self.again(room, &aide.parent)) else { return Ok(()) };
        let Some(aide) = self.aides.get_mut(id).filter(|aide| !aide.is_closed) else { return Ok(()) };
        let mark = ["updatedAt", "status", "itemCount"].map(|name| thread[name].to_string()).concat();
        let is_due = self.has_news && takes_steps(thread) && aide.looked.is_some_and(|at| at.elapsed() >= again);
        if aide.mark == mark && !is_due {
            return Ok(());
        }
        let Some(chat) = self.chats.get_mut(&aide.parent) else { return Ok(()) };
        aide.looked = Some(Instant::now());
        let answer = api.get(&bounded(id), if aide.mark == mark { &aide.answer } else { "" })?;
        if answer.status == 304 {
            return Ok(());
        }
        let answer_mark = answer.mark.clone();
        let whole = match read(answer) {
            Ok((whole, _)) => whole,
            Err(why) if why == ENDED => return Err(why),
            Err(_) => {
                aide.is_closed = true;
                return Ok(());
            }
        };
        (aide.mark, aide.answer) = (mark, answer_mark);
        let projection = &whole["projection"];
        let mut news: Vec<SessionReport> = Vec::new();
        let mut events = events(thread, projection);
        // What it asks stands in the chat of its Claude as well.
        events.retain(|e| e.kind == Kind::Tool && aide.told.insert(e.name.clone()));
        events.sort_by_key(|e| e.at);
        for event in events.iter().skip(events.len().saturating_sub(MOST_STEPS)) {
            let hook = event.hook.to_string();
            let step = Json::parse(&hook).ok().and_then(|hook| hook_translator::translate(&hook, 0, &link.label, true));
            news.extend(step.map(|step| SessionReport { todo: step.todo.clone(), ..step.of_agent() }));
        }
        let mut words = words_of_turn(thread, projection);
        words.retain(|(id, _)| aide.told.insert((*id).to_owned()));
        let from = words.len().saturating_sub(HEARD);
        // Its steps stand in the first message of all.
        news.extend(words.iter().enumerate().map(|(i, (_, said))| crew::heard(said, i >= from)).filter(|own| *own != SessionReport::default()));
        for own in news {
            chat.last = time::now().max(chat.last + 1);
            let own = SessionReport { sent_at: chat.last, ..own };
            room.apply(&SessionReport { sent_at: chat.last, agent: Some(aide.id.clone()), agent_name: Some(aide.name.clone()), own: Some(Box::new(own)), ..about(link, &aide.parent) });
        }
        Ok(())
    }
}

/// The agents in a chat that work now, by the id of their own chat.
fn aides(parent: &str, projection: &Value, told: &HashSet<String>) -> HashMap<String, Aide> {
    // Its end is only told once, so whoever goes on after that would stay for ever.
    let is_over = |item: &Value| told.contains(&format!("{}>", string(item, "id")));
    let items = list(projection, "visibleTurnItems").iter().map(|v| &v["item"]).filter(|item| item["type"] == "subagent" && item["origin"] == "provider_native" && is_running(item) && !is_over(item));
    let aide = |item: &Value| {
        let child = string(item, "childThreadId");
        let aide = Aide { parent: parent.into(), id: fingerprint::of(string(item, "id"), 8), name: name_of_agent(item).into(), mark: String::new(), answer: String::new(), told: HashSet::new(), looked: None, is_closed: false };
        (!child.is_empty()).then(|| (child.to_owned(), aide))
    };
    items.filter_map(aide).collect()
}

fn name_of_agent(item: &Value) -> &str {
    Some(string(item, "title")).filter(|title| !title.is_empty()).unwrap_or("Agent")
}

/// What was said to an agent, or what it said. T3 Code sends a long text only once, and then it stands in the list of the agents.
fn text_of_agent<'a>(projection: &'a Value, item: &'a Value, name: &str) -> &'a str {
    match string(item, name) {
        "" => list(projection, "subagents").iter().find(|a| a["id"] == item["subagentId"] && !a["id"].is_null()).map_or("", |a| string(a, name)),
        text => text,
    }
}

/// Nobody can say that it has finished.
fn is_stopped(status: &Value) -> bool {
    matches!(status.as_str(), Some("cancelled" | "interrupted" | "rolled_back"))
}

/// Those who have begun and not ended.
fn open_agents(events: &[Event]) -> Vec<(String, String)> {
    let of = |name: &'static str| events.iter().filter(move |e| e.kind == Kind::Agent && e.hook["hook_event_name"] == name);
    let is_open = |e: &&Event| !of("SubagentStop").any(|end| end.hook["agent_id"] == e.hook["agent_id"]);
    of("SubagentStart").filter(is_open).map(|e| (string(&e.hook, "agent_id").into(), string(&e.hook, "agent_type").into())).collect()
}

/// Asks a chat about its own work, in a side chat that is gone again afterwards. T3 Code tells that one what the chat has done until now, and its work goes on.
pub fn ask_itself(api: &T3Api, thread: &str, text: &str, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
    ask_within(api, thread, text, Duration::from_millis(itself::PATIENCE.unsigned_abs()), is_wanted)
}

fn ask_within(api: &T3Api, thread: &str, text: &str, patience: Duration, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
    let until = Instant::now() + patience;
    let side = format!("{QUESTION}{}", plugin_t3::new_id());
    let open = Open::new();
    let asked = plugin_t3::ask_aside(api, thread, &side, text);
    if asked.as_ref().is_err_and(|why| why == t3_api::NO_SIDE_CHATS) {
        return asked.map(|()| String::new()).map_err(Problem::Other); // There is nothing to delete.
    }
    let answer = asked.map_err(Problem::Other).and_then(|()| wait_for_answer(api, &side, until, is_wanted));
    delete_side(api, &side, open);
    answer
}

/// So many side chats of this program are not deleted yet.
static OPEN: AtomicUsize = AtomicUsize::new(0);

/// One of them, until it is deleted or given up.
struct Open;

impl Open {
    fn new() -> Open {
        OPEN.fetch_add(1, Ordering::AcqRel);
        Open
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Before the helper ends, and after nobody wants an answer any more: the side chats would stay behind without it.
pub fn finish(patience: Duration) {
    let end = Instant::now() + patience;
    while OPEN.load(Ordering::Acquire) > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Also if T3 Code does not do it at once. If it never does, or this program ends before, `tidy_up` does it later.
fn delete_side(api: &T3Api, side: &str, open: Open) {
    let (mine, id) = (api.clone(), side.to_owned());
    let (done, is_done) = mpsc::channel::<()>();
    let work = move || {
        let _until_then = (done, open);
        let _ = DELETE_AFTER.iter().any(|pause| {
            std::thread::sleep(*pause);
            plugin_t3::delete_question(&mine, &id).is_ok()
        });
    };
    if std::thread::Builder::new().stack_size(512 * 1024).spawn(work).is_ok() {
        let _ = is_done.recv_timeout(DELETED_WITHIN);
    } else {
        let _ = plugin_t3::delete_question(api, side);
    }
}

/// Deletes the side chats of questions whose helper was closed before the answer came.
pub fn tidy_up(api: &T3Api, shell: &Value) {
    let is_forgotten = |t: &&Value| string(t, "id").starts_with(QUESTION) && t["deletedAt"].is_null() && moment(t, "updatedAt").is_some_and(|at| time::now() - at > FORGOTTEN);
    for thread in list(shell, "threads").iter().filter(is_forgotten) {
        let _ = plugin_t3::delete_question(api, string(thread, "id"));
    }
}

/// The list of all chats there.
pub fn shell(api: &T3Api) -> Result<Value, String> {
    let (mut shell, _) = read(api.get(SHELL, "")?)?;
    fill_in(&mut shell);
    Ok(shell)
}

/// How the last turn of a chat has ended, as a hook of Claude Code would tell it. None: it is not over.
pub fn end_of(api: &T3Api, thread: &Value) -> Result<Option<Value>, String> {
    let (whole, _) = read(api.get(&bounded(string(thread, "id")), "")?)?;
    let projection = &whole["projection"];
    let said = list(projection, "visibleTurnItems").iter().map(|v| &v["item"]).rfind(|i| matches!(string(i, "type"), "user_message" | "assistant_message"));
    let said = said.filter(|i| i["type"] == "assistant_message").map_or("", |item| words(projection, item));
    Ok(end_of_turn(thread, projection, said, Vec::new()).map(|end| end.hook))
}

fn wait_for_answer(api: &T3Api, thread: &str, until: Instant, is_wanted: &dyn Fn() -> bool) -> Result<String, Problem> {
    while Instant::now() < until {
        // The end of the helper waits for it, so it looks more often whether anybody does than it asks.
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(200));
            if !is_wanted() {
                return Err(Problem::Left);
            }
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
    read(api.get(path, "")?).map(|(value, _)| value)
}

/// Also how far its clock is behind ours, if it says so.
fn read(answer: Answer) -> Result<(Value, Option<i64>), String> {
    match answer.status {
        200 => serde_json::from_str(&answer.text).map(|value| (value, answer.clock)).map_err(|_| "T3 Code gave an answer that is no JSON.".into()),
        401 | 403 => Err(ENDED.into()),
        status => Err(format!("T3 Code answered with {status}.")),
    }
}

/// Asks for all that changes in this list. If T3 Code cannot say what has happened since then, we read the list again.
fn from_there(sequence: i64, shell: &Value) -> Json<'_> {
    let text = |name: &str| Json::string(string(shell, name));
    let mut payload = vec![("afterSequence".into(), Json::Number(sequence.to_string().into())), ("eventLogId".into(), text("eventLogId"))];
    if !string(shell, "projectIdentities").is_empty() {
        payload.push(("knownProjectIdentities".into(), text("projectIdentities")));
    }
    payload.extend(["httpSnapshotFallback", "omitOlderSettled", "compactShell", "acceptShellDeltas"].map(|name| (name.into(), Json::Bool(true))));
    Json::Object(payload)
}

/// T3 Code leaves out what has its usual value, and so also the chats and projects while there are none.
fn fill_in(shell: &mut Value) {
    if shell["compactShell"] == true {
        for name in ["threads", "projects"] {
            if shell[name].is_null() {
                shell[name] = json!([]);
            }
        }
    }
}

/// Does to the list what T3 Code says has changed. False: this is not enough, and the list has to be read again.
fn take_in(shell: &mut Value, change: &Value) -> bool {
    if change["kind"] == "snapshot" {
        // With this mark, it has only more about the projects, and we know where they are.
        if change["resolvedRepositoryIdentityRoots"].is_null() {
            shell.clone_from(&change["snapshot"]);
            fill_in(shell);
        }
        return shell["threads"].is_array();
    }
    let Some(all) = shell.as_object_mut() else { return false };
    let mut put = |name: &str, id: &Value, new: Option<&Value>| {
        let Some(rows) = all.get_mut(name).and_then(Value::as_array_mut) else { return false };
        match (rows.iter().position(|row| row["id"] == *id), new) {
            (Some(at), Some(new)) => rows[at] = new.clone(),
            (Some(at), None) => drop(rows.remove(at)),
            (None, Some(new)) => rows.push(new.clone()),
            (None, None) => {}
        }
        true
    };
    let is_active = change["location"] != "archive";
    let is_done = match string(change, "kind") {
        "thread.updated" => put("threads", &change["thread"]["id"], is_active.then_some(&change["thread"])),
        "thread.removed" if is_active => put("threads", &change["threadId"], None),
        "project.updated" => put("projects", &change["project"]["id"], Some(&change["project"])),
        "project.removed" => put("projects", &change["projectId"], None),
        "thread.patched" if is_active => {
            let rows = all.get_mut("threads").and_then(Value::as_array_mut);
            let row = rows.and_then(|rows| rows.iter_mut().find(|row| row["id"] == change["threadId"])).and_then(Value::as_object_mut);
            match (row, change["patch"].as_object()) {
                (Some(row), Some(patch)) => {
                    row.extend(patch.clone());
                    true
                }
                _ => false,
            }
        }
        "thread.removed" | "thread.patched" | "cursor" | "synchronized" => true,
        _ => false,
    };
    if change["sequence"].is_number() {
        all.insert("snapshotSequence".into(), change["sequence"].clone());
    }
    is_done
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
pub fn words<'a>(projection: &'a Value, item: &'a Value) -> &'a str {
    match string(item, "text") {
        "" => list(projection, "messages").iter().find(|m| m["id"] == item["messageId"] && !m["id"].is_null()).map_or("", |m| string(m, "text")),
        text => text,
    }
}

/// A message that T3 Code itself has written, so that Claude goes on.
pub fn is_from_t3(item: &Value) -> bool {
    GOES_ON.iter().any(|start| string(item, "messageId").starts_with(start))
}

/// The latest prompt with the name of its task, from the first words of Claude that say what it will do. All of them are here at each look.
fn named_task(thread: &Value, projection: &Value) -> Option<(String, String)> {
    let mut found = None;
    let mut prompt = "";
    for item in list(projection, "visibleTurnItems").iter().map(|v| &v["item"]).filter(|item| item["threadId"].is_null() || item["threadId"] == thread["id"]) {
        match string(item, "type") {
            "user_message" if item["idleCompaction"].is_null() && !is_from_t3(item) => (prompt, found) = (string(item, "id"), None),
            "assistant_message" if found.is_none() => {
                let words = hook_translator::sort_out(words(projection, item));
                found = words.name.or_else(|| classroom_core::task_name(&words.said));
            }
            _ => {}
        }
    }
    found.map(|name| (prompt.to_owned(), name))
}

/// So many messages are told at most when a chat is read for the first time.
const HEARD: usize = 3;
/// So many steps of an agent are told at most at once.
const MOST_STEPS: usize = 40;

/// What Claude has written since the latest prompt, with the id of each message.
fn words_of_turn<'a>(thread: &Value, projection: &'a Value) -> Vec<(&'a str, &'a str)> {
    let mut all = Vec::new();
    for item in list(projection, "visibleTurnItems").iter().map(|v| &v["item"]).filter(|item| item["threadId"].is_null() || item["threadId"] == thread["id"]) {
        match string(item, "type") {
            "user_message" if item["idleCompaction"].is_null() => all.clear(),
            "assistant_message" if item["streaming"] != true && !is_running(item) => all.push((string(item, "id"), words(projection, item))),
            _ => {}
        }
    }
    all.retain(|(id, said)| !id.is_empty() && !said.trim().is_empty());
    all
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
        // T3 Code leaves such a card open when the person has gone on without it.
        let is_open = is_running(item) && !(kind == "link_request" && thread["pendingRuntimeRequest"].is_null());
        // What Claude asks counts only while it waits for the answer.
        let mut asks = |first: Value, answered: Value| if is_open { add(false, Kind::Asks, first) } else { add(true, Kind::Answered, answered) };
        match kind {
            // T3 Code writes it so that Claude goes on with its task, which stays.
            "user_message" if item["idleCompaction"].is_null() && is_from_t3(item) => {
                said.clear();
                add(false, Kind::News, json!({ "hook_event_name": "UserPromptSubmit", "prompt": "<task-notification>" }));
            }
            "user_message" if item["idleCompaction"].is_null() => {
                said.clear();
                add(false, Kind::Prompt, json!({ "hook_event_name": "UserPromptSubmit", "prompt": words(item), "steers": item["inputIntent"] == "steer" }));
            }
            "assistant_message" => said = words(item),
            "subagent" if item["origin"] == "provider_native" => {
                let agent = fingerprint::of(id, 8);
                let name = name_of_agent(item);
                let (prompt, result) = (text_of_agent(projection, item, "prompt"), text_of_agent(projection, item, "result"));
                names.push((name, agent.clone()));
                if is_open {
                    agents.push(json!({ "type": "subagent", "status": "running", "id": agent, "agent_type": name }));
                }
                add(false, Kind::Agent, json!({ "hook_event_name": "SubagentStart", "agent_id": agent, "agent_type": name, "title": item["title"], "prompt": prompt }));
                if !is_open {
                    add(true, Kind::Agent, json!({ "hook_event_name": "SubagentStop", "agent_id": agent, "agent_type": name, "title": item["title"], "prompt": prompt, "last_assistant_message": result, "status": item["status"] }));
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
                    // T3 Code before 0.1.9 writes the tool before it.
                    "command" => ("Bash", json!({ "command": prompt.strip_prefix("Bash: ").unwrap_or(prompt) })),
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
                let code = item["exitCode"].as_i64().filter(|code| *code != 0);
                let is_over = matches!(string(item, "status"), "failed" | "completed");
                if string(item, "status") == "failed" || is_over && code.is_some() {
                    let mut hook = of("PostToolUseFailure");
                    // T3 Code leaves out what a command wrote. The code still says that it failed.
                    let said = match &item["output"] {
                        Value::Null => String::new(),
                        Value::String(said) => said.clone(),
                        more => more.to_string(),
                    };
                    hook["error"] = if said.trim().is_empty() { format!("Exit code {}", code.unwrap_or(1)) } else { said }.into();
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

/// The commands that run in the background. The list of chats leaves them out while a turn goes on, but the chat itself has them.
fn tasks<'a>(thread: &'a Value, projection: &'a Value) -> Vec<Task<'a>> {
    let active = &thread["activeProviderThreadId"];
    let of_chat = list(projection, "providerThreads").iter().filter(|p| active.is_null() || p["id"] == *active).flat_map(|p| list(p, "pendingBackgroundTasks"));
    let mut all: Vec<Task> = Vec::new();
    for task in list(thread, "pendingBackgroundTasks").iter().chain(of_chat) {
        let (id, kind) = (string(task, "taskId"), string(task, "kind"));
        // T3 Code itself looks at a pull request, and agents have their own signs.
        if id.is_empty() || kind == "subagent" || id.starts_with("pull-request-watch:") || all.iter().any(|t| t.id == id) {
            continue;
        }
        all.push(Task { id, words: string(task, "description"), command: "", is_monitor: kind == "monitor", is_awaited: task["awaited"] == true });
    }
    all
}

/// T3 Code leaves out what a command wrote, and also calls one done that only went on in the background. That one ends at once, or is in its list.
fn result_of(thread: &Value, item: &Value, took: i64) -> Value {
    let goes_on = list(thread, "pendingBackgroundTasks").iter().any(|task| task["kind"] == "command");
    if goes_on || took < SECOND {
        json!({ "backgroundTaskId": "" })
    } else if item["outputIndicatesFailure"] == true {
        // T3 Code has seen an error in its output, but the command itself did not fail. Whether tests passed is not known then.
        json!({ "backgroundTaskId": "", "outputIndicatesFailure": true })
    } else {
        json!({})
    }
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
    // The list can be a moment older than the chat, where the next turn has begun already. One that is only queued does not count.
    if list(projection, "runs").iter().any(|r| r["id"] != run && is_busy(string(r, "status")) && r["status"] != "queued") {
        return None;
    }
    let at = moment(thread, "latestRunCompletedAt").or(of_run.and_then(|r| moment(r, "completedAt"))).or(moment(thread, "updatedAt"))?;
    let status = of_run.map_or(status, |r| string(r, "status"));
    let (hook, kind) = match status {
        "completed" if thread["hasActionableProposedPlan"] == true => (json!({ "hook_event_name": "PreToolUse", "tool_name": "ExitPlanMode", "tool_input": {} }), "plan".to_owned()),
        // Again when the last of its agents in the background is done.
        "completed" | "idle" | "" => {
            let tasks = tasks(thread, projection);
            // And again when the last of its commands is done.
            let awaited = if waiting::is_waiting(&tasks, said) { tasks.iter().map(|t| t.id).collect::<Vec<_>>().join(" ") } else { String::new() };
            let name = format!("done{}{awaited}", agents.len());
            let more = tasks.iter().map(|t| json!({ "id": t.id, "type": if t.is_monitor { "monitor" } else { "shell" }, "status": "running", "description": t.words, "awaited": t.is_awaited }));
            let all: Vec<Value> = agents.into_iter().chain(more).collect();
            (json!({ "hook_event_name": "Stop", "last_assistant_message": said, "background_tasks": all }), name)
        }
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
    use classroom_core::{Session, SessionStatus, StepState};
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
        assert_eq!(Ok((at("fd12::1", USUAL_PORT), "ABCD1234".into())), place("fd12::1 ABCD1234"));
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
            let why = if far == "example.com" { NOT_NEAR_NAME } else { NOT_NEAR };
            assert_eq!(Err(why), addresses(far, 80, false), "{far}");
        }
        assert_eq!(Ok(vec!["192.168.1.7:80".parse().unwrap()]), addresses("192.168.1.7", 80, false));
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
        /// What it does with a request for something with this in its path.
        ill: Option<(&'static str, Ill)>,
        /// So far its clock is behind.
        behind: i64,
        /// It tells by itself what happens, and this is all that it has told.
        tells: bool,
        news: Vec<Value>,
        /// The connection stands, but nothing comes through any more.
        is_mute: bool,
        /// It takes the next command, but the line breaks before it can say so.
        breaks: bool,
        /// It is from before 0.1.0.
        is_old: bool,
        /// It takes its time to delete a chat.
        deletes_slowly: bool,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Ill {
        Silent,
        Drips,
        Half,
        Huge,
        Endless,
    }

    const KEY: &str = "abcdefghijklmnopqrstuvwxyz.123";

    fn serve(stream: std::net::TcpStream, mine: &Mutex<Says>) {
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        while reader.read_line(&mut head).is_ok_and(|n| n > 2) {}
        let length = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        let mut body = String::new();
        let _ = (&mut reader).take(length).read_to_string(&mut body);
        let mut says = lock(mine);
        let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
        let has_key = head.contains(&format!("Authorization: Bearer {KEY}\r\n"));
        says.asked.push(format!("{path} {has_key} {body}"));
        let (status, answer) = match path.split('?').next().unwrap() {
            "/.well-known/t3/environment" => (200,
                json!({ "environmentId": says.environment, "label": "linux-box", "orchestrationProtocolVersion": if says.is_old { 1 } else { 2 } })),
            "/oauth/token" if body.contains("subject_token=GOODCODE") => (200, json!({ "access_token": KEY, "expires_in": 2_592_000 })),
            "/oauth/token" => (400, json!({})),
            _ if !has_key || says.is_revoked => (401, json!({})),
            "/ws" => {
                drop(says);
                return converse(reader, mine);
            }
            "/api/orchestration/shell" => (200, says.shell.clone()),
            chat => says.chats.iter().find(|(id, _)| chat.contains(&escaped(id))).map_or((404, json!({})),
                |(_, c)| (200, if says.is_old { json!({ "thread": c }) } else { json!({ "projection": c }) })),
        };
        let (ill, date) = (says.ill.filter(|(part, _)| path.contains(part)).map(|(_, ill)| ill), written(time::now() - says.behind));
        drop(says);
        let (answer, to) = (answer.to_string(), &mut reader.get_ref());
        // As T3 Code does: the mark is a hash of the whole answer.
        let mark = format!("W/\"tbs-{}\"", fingerprint::of(&answer, 32));
        let is_known = path.contains("/threads/") && status == 200 && head.contains(&format!("If-None-Match: {mark}\r\n"));
        let (status, answer) = if is_known { (304, String::new()) } else { (status, answer) };
        let head = |length: usize| format!("HTTP/1.1 {status} x\r\nDate: {date}\r\nETag: {mark}\r\nContent-Length: {length}\r\n\r\n");
        let slowly = |mut to: &std::net::TcpStream, text: &str, times: usize| (0..times).all(|_| to.write_all(text.as_bytes()).is_ok_and(|()| {
            std::thread::sleep(Duration::from_millis(100));
            true
        }));
        match ill {
            None => drop(write!(to, "{}{answer}", head(answer.len()))),
            Some(Ill::Silent) => std::thread::sleep(Duration::from_secs(20)),
            Some(Ill::Drips) => _ = slowly(to, "H", 200),
            Some(Ill::Endless) => _ = write!(to, "HTTP/1.1 200 x\r\n\r\n[").is_ok() && slowly(to, "1,", 200),
            Some(Ill::Half) => drop(write!(to, "{}{}", head(answer.len()), &answer[..answer.len() / 2])),
            Some(Ill::Huge) => drop(write!(to, "{}{answer}", head(1 << 30))),
        }
    }

    /// "Mon, 28 Dec 2026 14:26:45 GMT"
    fn written(at: Time) -> String {
        let text = time::format(at);
        let month = time::MONTHS[text[5..7].parse::<usize>().unwrap() - 1];
        format!("Mon, {} {} {} {} GMT", &text[8..10], &month[..3], &text[..4], &text[11..19])
    }

    /// The WebSocket: news, signs of life and commands.
    fn converse(mut reader: BufReader<std::net::TcpStream>, mine: &Mutex<Says>) {
        let say = |mut to: &std::net::TcpStream, words: Value| {
            let words = words.to_string();
            let mut out = vec![0x81, 126];
            out.extend((words.len() as u16).to_be_bytes());
            out.extend(words.as_bytes());
            let _ = to.write_all(&out);
        };
        if !lock(mine).tells && !lock(mine).breaks {
            let _ = write!(reader.get_mut(), "HTTP/1.1 404 x\r\n\r\n");
            return;
        }
        let _ = write!(reader.get_mut(), "HTTP/1.1 101 x\r\n\r\n");
        reader.get_ref().set_read_timeout(Some(Duration::from_millis(10))).unwrap();
        let (mut told, mut follows) = (0, false);
        loop {
            let there = if reader.buffer().is_empty() { reader.get_ref().peek(&mut [0]) } else { Ok(1) };
            if there.as_ref().is_ok_and(|n| *n > 0) {
                let mut head = [0; 2];
                reader.read_exact(&mut head).unwrap();
                let mut size = usize::from(head[1] & 127);
                if size == 126 {
                    let mut long = [0; 2];
                    reader.read_exact(&mut long).unwrap();
                    size = u16::from_be_bytes(long).into();
                }
                let mut words = vec![0; size + 4];
                reader.read_exact(&mut words).unwrap();
                let words = String::from_utf8(words[4..].to_vec()).unwrap();
                let mut says = lock(mine);
                says.asked.push(format!("ws {words}"));
                if words.contains("dispatchCommand") {
                    if std::mem::take(&mut says.breaks) {
                        return;
                    }
                    if says.deletes_slowly && words.contains("thread.delete") {
                        drop(says);
                        std::thread::sleep(Duration::from_secs(6));
                        return;
                    }
                    say(reader.get_ref(), json!({ "_tag": "Exit", "requestId": "1", "exit": { "_tag": "Success" } }));
                } else if words.contains("Ping") && !says.is_mute {
                    say(reader.get_ref(), json!({ "_tag": "Pong" }));
                }
                if words.contains(NEWS) {
                    (told, follows) = (says.news.len(), true);
                }
            } else if there.is_ok() {
                return; // They hung up.
            }
            let says = lock(mine);
            if says.is_revoked {
                return;
            }
            if follows && !says.is_mute && says.news.len() > told {
                say(reader.get_ref(), json!({ "_tag": "Chunk", "requestId": "1", "values": says.news[told..] }));
                told = says.news.len();
            }
        }
    }

    impl There {
        fn new() -> There {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let says = Arc::new(Mutex::new(Says { environment: "env-far".into(), shell: json!({ "threads": [], "projects": [] }), ..Default::default() }));
            let mine = says.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mine = mine.clone();
                    std::thread::spawn(move || serve(stream, &mine));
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

    /// Not so exact: other work can be going on.
    fn soon(what: &str, is_so: impl Fn() -> bool) -> Duration {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(15), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
        start.elapsed()
    }

    fn how(room: &Room) -> String {
        room.remote().list()[0].state.clone()
    }

    /// Connected, but without the thread that asks.
    fn connected(there: &There, temp: &TempDir) -> (Arc<Room>, Reader) {
        let room = room(temp);
        room.remote().link(&there.link(), "", "").unwrap();
        (room, Reader::new("env-far"))
    }

    fn only(room: &Room) -> Session {
        let state = state(room);
        assert_eq!(1, state.tables.len() + state.sofa.len() + state.helpers.len());
        let one = [state.tables, state.sofa, state.helpers].concat().remove(0);
        Session { aides: state.aides.into_iter().map(Arc::new).collect(), ..one }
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
        let read = |n: usize| json!({ "toolName": "Read", "input": { "file_path": format!("/srv/{n}.rs") } });
        let look = |n: usize| item(n, "dynamic_tool", 600 - n as i64 * 40, 599 - n as i64 * 40, read(n));
        let long = |more: Value| [vec![edit(90, 700), test(91, 680, 600, more)], (0..13).map(look).collect()].concat();
        assert_eq!("wrap-up", first(long(json!({})), json!([])));
        assert_eq!("", first(long(json!({ "input": "cargo test | tail" })), json!([])), "T3 Code does not say how that went");
        assert_eq!("", first(long(json!({ "completedAt": ago(680) })), json!([])), "it only began in the background");
        assert_eq!("", first(long(json!({})), json!([{ "kind": "command", "taskId": "b" }])), "it was moved to the background");
    }

    #[test]
    fn what_goes_wrong_there_is_seen_here() {
        let run = |items: Vec<Value>| {
            let (there, temp) = (There::new(), TempDir::new());
            let (room, mut reader) = connected(&there, &temp);
            {
                let mut says = lock(&there.says);
                says.shell = json!({ "projects": [], "threads": [thread("mcp:t1", "running")] });
                says.chats.insert("mcp:t1".into(), chat("mcp:t1", "running", [vec![prompt()], items].concat()));
            }
            assert_eq!(Ok(true), look(&room, &mut reader));
            let one = only(&room);
            let words = one.insight(time::now()).map_or(String::new(), |i| format!("{} / {}", i.head, i.hint));
            (words, one.boosts(time::now()).first.map_or("", |b| b.id), one.said)
        };
        // As T3 Code 0.1.0 to 0.1.18 send it: no output, but its exit code or a mark.
        let item = |n: i64, kind: &str, more: Value| {
            let mut item = json!({ "id": format!("x{n}"), "type": kind, "status": "completed", "startedAt": ago(48 - 2 * n), "completedAt": ago(47 - 2 * n) });
            more.as_object().unwrap().iter().for_each(|(name, value)| item[name] = value.clone());
            item
        };
        let tries = |failed: Value| (0..3).flat_map(|i| {
            let mut test = json!({ "input": "cargo test", "outputOmitted": true });
            failed.as_object().unwrap().iter().for_each(|(name, value)| test[name] = value.clone());
            [item(3 * i, "dynamic_tool", json!({ "toolName": "Read", "input": { "file_path": "/srv/a.rs" } })),
                item(3 * i + 1, "file_change", json!({ "fileName": "/srv/a.rs" })), item(3 * i + 2, "command_execution", test)]
        }).collect::<Vec<_>>();
        for failed in [json!({ "exitCode": 101 }), json!({ "status": "failed" }), json!({ "outputIndicatesFailure": true })] {
            let (words, boost, _) = run(tries(failed.clone()));
            assert_eq!(("Its fixes don't work / Still wrong after 3 changes.", "rethink"), (&*words, boost), "{failed}");
        }
        assert_eq!("Going well / 1 file changed", run(tries(json!({ "exitCode": 0 }))).0);
        let grep = (0..6).map(|i| item(i, "command_execution", json!({ "input": format!("grep x{i} a.rs"), "exitCode": 1 }))).collect();
        assert_eq!("Going well / 6 steps so far", run(grep).0, "it only found nothing");
        // What it writes in between counts, once all of it is there.
        let wrote = |n: i64, text: &str, more: Value| { let mut item = item(n, "assistant_message", more); item["text"] = text.into(); item };
        let read = || item(1, "dynamic_tool", json!({ "toolName": "Read", "input": { "file_path": "/srv/a.rs" } }));
        let (words, boost, said) = run(vec![wrote(0, "I look at the server.", json!({})), read(), wrote(2, "I assume that the port is 8080.", json!({}))]);
        assert_eq!(("It guesses / It wrote \"i assume\".", "look", "I assume that the port is 8080."), (&*words, boost, &*said));
        let (words, _, said) = run(vec![wrote(0, "I look at the server.", json!({})), read(), wrote(2, "I assu", json!({ "status": "running", "streaming": true }))]);
        assert_eq!(("Going well / 1 step so far", "I look at the server."), (&*words, &*said));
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

        // Claude's own words name the task, once.
        let plan = |text: &str| json!({ "id": "i5", "type": "assistant_message", "status": "completed", "text": text, "startedAt": ago(3), "completedAt": ago(3) });
        for text in ["Let me look around.", "I'll speed up the search, then test it.", "I'll fix the page."] {
            let mut named = thread("mcp:t1", "running");
            named["itemCount"] = text.len().into();
            set(named, chat("mcp:t1", "running", vec![prompt(), tests("completed"), question("completed"), plan(text)]));
            look(&room, &mut reader).unwrap();
            assert_eq!(if text.starts_with("Let") { "" } else { "Speed up the search" }, only(&room).task_name);
        }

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

    /// The answers are those of a real 0.0.45, without what nobody reads.
    #[test]
    fn a_chat_of_an_old_t3_code_is_a_character_too() {
        let (there, temp) = (There::new(), TempDir::new());
        lock(&there.says).is_old = true;
        lock(&there.says).tells = true;
        let (room, mut reader) = connected(&there, &temp);
        let step = |kind: &str, seconds: i64, payload: Value| json!({ "id": format!("e-{kind}-{seconds}"), "kind": kind, "payload": payload, "turnId": "u1", "createdAt": ago(seconds) });
        let set = |state: &str, session: &str, waits: bool, activities: Vec<Value>, said: &str| {
            let mut says = lock(&there.says);
            let sequence = says.shell["snapshotSequence"].as_i64().unwrap_or(0) + 1;
            let turn = json!({ "turnId": "u1", "state": state, "requestedAt": ago(60), "completedAt": if state == "running" { Value::Null } else { ago(1).into() } });
            let mut thread = json!({ "id": "t 1", "projectId": "p", "title": "Faster search", "modelSelection": { "model": "some-model" }, "runtimeMode": "full-access",
                "interactionMode": "plan", "latestTurn": turn, "updatedAt": ago(1), "settledOverride": null, "session": { "status": session, "providerName": "claudeAgent" } });
            let mut row = thread.clone();
            (row["hasPendingApprovals"], row["updatedAt"]) = (waits.into(), format!("{sequence}").into());
            says.shell = json!({ "snapshotSequence": sequence, "projects": [{ "id": "p", "workspaceRoot": "/srv/shop" }], "threads": [row] });
            let message = |id: &str, role: &str, text: &str, seconds: i64| json!({ "id": id, "role": role, "text": text, "streaming": false, "createdAt": ago(seconds), "updatedAt": ago(seconds) });
            thread["messages"] = json!([message("m1", "user", "Make the search faster", 50), message("m0", "reasoning", "Hm", 49), message("m2", "assistant", said, 2)]);
            thread["activities"] = activities.into();
            says.chats.insert("t 1".into(), thread);
        };
        let bash = |kind: &str, seconds: i64, status: &str, detail: &str| step(kind, seconds, json!({ "itemType": "command_execution", "toolCallId": "toolu_1", "status": status, "detail": detail, "data": { "toolName": "Bash" } }));
        let start = || bash("tool.started", 20, "inProgress", "Bash: {}");
        set("running", "running", false, vec![start(), bash("tool.updated", 19, "inProgress", "Bash: npm test")], "Let me see.");
        assert_eq!(Ok(true), look(&room, &mut reader));
        let one = only(&room);
        assert_eq!((SessionStatus::Working, "npm test", "Make the search faster", "/srv/shop"), (one.status, &*one.action, &*one.task, &*one.folder));

        let asks = || step("approval.requested", 10, json!({ "requestId": "r1", "requestKind": "command", "detail": "Bash: npm test" }));
        set("running", "running", true, vec![start(), asks()], "Let me see.");
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::NeedsYou, only(&room).status);
        let api = || room.remote().api("env-far").unwrap().unwrap();
        let (asked, way) = (super::super::asked::Asked::default(), super::super::asked::Way::There(api()));
        let card: Value = serde_json::from_str(&asked.show("k", "t 1", &way).unwrap().unwrap()).unwrap();
        assert_eq!((json!("r1"), json!(true), json!([["command", "npm test"]])), (card["id"].clone(), card["isWhole"].clone(), card["parts"].clone()));
        assert!(asked.answer("k", "t 1", &way, "r1", (Some(true), &[]), &|_| {}).is_ok());

        // What comes after its end says nothing new.
        let done = || vec![start(), asks(), step("approval.resolved", 9, json!({ "requestId": "r1" })), bash("tool.completed", 5, "completed", "Bash: npm test"), bash("tool.updated", 4, "inProgress", "Bash: npm test")];
        set("completed", "ready", false, done(), "All 12 tests pass.");
        assert_eq!(Ok(false), look(&room, &mut reader));
        assert_eq!((SessionStatus::Finished, "All 12 tests pass."), (only(&room).status, &*only(&room).said));

        // It hears what the person has set for this chat, and nothing that it does not know.
        assert_eq!((Ok(()), Ok(())), (plugin_t3::say_to(&api(), "t 1", "Go on", "7", false), plugin_t3::settle_to(&api(), "t 1")));
        assert_eq!(Ok(()), plugin_t3::unsettle_to(&api(), "t 1"));
        assert!(plugin_t3::ask_to(&api(), "t 1", "Which port?", "8").is_err_and(|e| e.contains("no side chats")));
        assert_eq!(Err(t3_api::OTHER_VERSION.into()), api().call("preview.list", Json::Object(Vec::new())));
        let took: Vec<Value> = lock(&there.says).asked.iter().filter_map(|a| serde_json::from_str(a.strip_prefix("ws ")?).ok()).map(|mut c: Value| c["payload"].take()).collect();
        let [answer, said, settled, back] = &took[..] else { panic!("{took:?}") };
        assert_eq!(("thread.approval.respond", "r1", "accept"), (string(answer, "type"), string(answer, "requestId"), string(answer, "decision")));
        assert_eq!(("thread.turn.start", "full-access", "plan", "Go on"), (string(said, "type"), string(said, "runtimeMode"), string(said, "interactionMode"), string(&said["message"], "text")));
        assert_eq!(("thread.unsettle", "t 1", "user"), (string(back, "type"), string(back, "threadId"), string(back, "reason")));
        assert_eq!(("thread.settle", "t 1"), (string(settled, "type"), string(settled, "threadId")));
        assert!([answer, said].iter().all(|c| time::parse(string(c, "createdAt")).is_some()));

        // A command that hangs is stopped before the message.
        assert_eq!(Ok(()), plugin_t3::say_to(&api(), "t 1", "In the background", "9", true));
        let took: Vec<Value> = lock(&there.says).asked.iter().filter_map(|a| serde_json::from_str(a.strip_prefix("ws ")?).ok()).map(|mut c: Value| c["payload"].take()).collect();
        let [.., stop, said] = &took[..] else { panic!("{took:?}") };
        assert_eq!(("thread.turn.interrupt", "t 1", "thread.turn.start"), (string(stop, "type"), string(stop, "threadId"), string(said, "type")));
        assert!(string(stop, "commandId") != string(said, "commandId") && time::parse(string(stop, "createdAt")).is_some());

        // It has no news, so it is asked again and again.
        let link = room.remote().find("env-far").unwrap();
        let mut way = Way { api: api(), clock: 0, news: None, shell: Value::Null };
        assert_eq!(Ok(false), reader.go_on(&room, &link, &mut way));
        assert!(way.news.is_none() && reader.no_news_until.is_some());
        lock(&there.says).shell = json!({ "snapshotSequence": 99, "projects": [], "threads": [] });
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty());
    }

    #[test]
    fn an_empty_list_is_a_list_too() {
        let mut shell = json!({ "snapshotSequence": 3, "compactShell": true });
        fill_in(&mut shell);
        assert_eq!((json!([]), json!([])), (shell["threads"].clone(), shell["projects"].clone()));
        let mut strange = json!({ "error": "x" });
        fill_in(&mut strange);
        assert!(strange["threads"].is_null(), "nobody has to leave because of that");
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

    /// T3 Code has a chat of its own for each agent, with its steps, and leaves out of the chat of its Claude what stands in its list of agents.
    #[test]
    fn an_agent_there_has_its_name_its_task_and_its_steps() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let agent = |status: &str| json!({ "id": "a1", "type": "subagent", "origin": "provider_native", "status": status, "subagentId": "n1", "childThreadId": "child", "title": "Check the levels",
            "prompt": "", "promptOmitted": true, "result": if status == "completed" { json!("All levels are fine.") } else { Value::Null }, "startedAt": ago(30), "completedAt": null, "updatedAt": ago(1) });
        let step = |id: &str, command: &str, status: &str| json!({ "id": id, "type": "command_execution", "status": status, "input": command, "startedAt": ago(20), "completedAt": if status == "completed" { ago(10).into() } else { Value::Null } });
        let says = |id: &str, text: &str| json!({ "id": id, "type": "assistant_message", "status": "completed", "text": text, "startedAt": ago(25), "completedAt": ago(25), "updatedAt": ago(25) });
        let look_again = |reader: &mut Reader, count: i64, status: &str, items: Vec<Value>| {
            let mut whole = chat("main-1", "running", vec![prompt(), agent(status)]);
            whole["subagents"] = json!([{ "id": "n1", "prompt": "Look at all levels.\nDefinition of done: each level can be won" }]);
            let mut child = thread("child", if status == "running" { "running" } else { "completed" });
            (child["creationSource"], child["lineage"], child["itemCount"]) = ("provider".into(), json!({ "relationshipToParent": "subagent", "parentThreadId": "main-1" }), count.into());
            let mut own = thread("main-1", "running");
            own["itemCount"] = count.into();
            set(&there, vec![(own, whole), (child, chat("child", "running", items))]);
            look(&room, reader).unwrap();
            only(&room)
        };
        let start = says("m1", "STEPS: Read levels > Play levels");
        look_again(&mut reader, 1, "running", vec![start.clone(), step("c1", "ls levels", "completed")]);
        let one = look_again(&mut reader, 2, "running", vec![start.clone(), step("c1", "ls levels", "completed"), says("m2", "Now I play.\nSTEP: Play levels"), step("c2", "npm test", "running")]);
        assert_eq!((1, "Check the levels", SessionStatus::Working, "Make the search faster"), (one.agents.len(), &*one.agents[0].name, one.status, &*one.task));
        assert!(!one.steps(time::now()).iter().any(|s| s.words == "Read levels"), "these are not the steps of its Claude");
        let aide = &one.aides[0];
        assert_eq!(("Check the levels", "Look at all levels. Definition of done: each level can be won", "each level can be won"), (aide.name(), &*aide.task.replace('\n', " "), &*aide.dod));
        assert_eq!((SessionStatus::Working, "Now I play."), (aide.status, &*aide.said));
        let states: Vec<_> = aide.steps(time::now()).into_iter().map(|s| (s.words, s.state)).collect();
        assert_eq!(vec![("Read levels".to_owned(), StepState::Done), ("Play levels".to_owned(), StepState::Now)], states);

        let one = look_again(&mut reader, 3, "completed", vec![start]);
        assert_eq!((0, SessionStatus::Finished, "All levels are fine."), (one.crew_at(time::now()).len(), one.aides[0].status, &*one.aides[0].said));
        assert!(reader.aides.is_empty(), "nobody asks for it any more");
        let one = look_again(&mut reader, 4, "running", Vec::new());
        assert_eq!((0, true), (one.crew_at(time::now()).len(), reader.aides.is_empty()), "its end has been told");
    }

    /// T3 Code cannot give that chat, or somebody has stopped the agent.
    #[test]
    fn an_agent_there_without_a_chat_or_an_end() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        for (count, status) in [(1, "running"), (2, "running"), (3, "interrupted")] {
            let agent = json!({ "id": "a1", "type": "subagent", "origin": "provider_native", "status": status, "childThreadId": "child", "title": "Check the levels", "prompt": "Look", "startedAt": ago(30), "completedAt": null, "updatedAt": ago(1) });
            let (mut own, mut child) = (thread("main-1", "running"), thread("child", "running"));
            (own["itemCount"], child["itemCount"]) = (count.into(), count.into());
            (child["creationSource"], child["lineage"]) = ("provider".into(), json!({ "relationshipToParent": "subagent" }));
            set(&there, vec![(own, chat("main-1", "running", vec![prompt(), agent]))]);
            lock(&there.says).shell["threads"].as_array_mut().unwrap().push(child);
            look(&room, &mut reader).unwrap();
        }
        let one = only(&room);
        assert_eq!((0, SessionStatus::Working, SessionStatus::Idle, "Look"), (one.crew_at(time::now()).len(), one.status, one.aides[0].status, &*one.aides[0].task));
    }

    #[test]
    fn a_chat_is_asked_about_its_own_work_and_nothing_stays() {
        let (there, temp) = (There::new(), TempDir::new());
        lock(&there.says).tells = true;
        let (room, mut reader) = connected(&there, &temp);
        let said = json!({ "id": "i9", "type": "assistant_message", "status": "completed", "text": "TASK: Login fix\nBLOCKED: No key", "startedAt": ago(1), "completedAt": ago(1), "updatedAt": ago(1) });
        lock(&there.says).chats.insert(QUESTION.into(), chat(QUESTION, "completed", vec![prompt(), said]));
        let answer = room.remote().ask_itself("env-far", "t 1", hook_translator::ASK_ITSELF, &|| true).map_err(|_| "failed");
        assert_eq!(Ok("TASK: Login fix\nBLOCKED: No key".to_owned()), answer);
        let sent = |there: &There| lock(&there.says).asked.iter().filter_map(|a| serde_json::from_str(a.strip_prefix("ws ")?).ok()).map(|mut c: Value| c["payload"].take()).filter(|c| c["type"].is_string()).collect::<Vec<Value>>();
        let all = sent(&there);
        let side = string(&all[0], "targetThreadId").to_owned();
        assert!(side.starts_with(QUESTION));
        assert_eq!((json!("t 1"), json!(true)), (all[0]["sourceThreadId"].clone(), all[0]["sideChat"].clone()));
        let kinds: Vec<_> = all.iter().map(|c| string(c, "type")).collect();
        assert_eq!(vec!["thread.fork", "thread.runtime-mode.set", "message.dispatch", "thread.delete"], kinds, "it may do nothing, before it is asked");
        assert_eq!("approval-required", string(&all[1], "runtimeMode"));
        assert!(all[1..].iter().all(|c| string(c, "threadId") == side), "nothing goes into the chat itself");
        // It has no character meanwhile.
        lock(&there.says).shell = json!({ "projects": [], "threads": [thread(&side, "running")] });
        look(&room, &mut reader).unwrap();
        assert!(state(&room).tables.is_empty());
        // Another one was forgotten there, because the helper was closed.
        let mut old = thread(&format!("{QUESTION}old"), "completed");
        old["updatedAt"] = ago(700).into();
        lock(&there.says).shell = json!({ "projects": [], "threads": [thread(&side, "running"), old], "snapshotSequence": 99 });
        look(&room, &mut reader).unwrap();
        let gone: Vec<_> = sent(&there).split_off(4).iter().map(|c| (string(c, "type").to_owned(), string(c, "threadId").to_owned())).collect();
        assert_eq!(vec![("thread.delete".to_owned(), format!("{QUESTION}old"))], gone);
        assert!(matches!(room.remote().ask_itself("gone", "t 1", "x", &|| true), Err(Problem::Left)));
        lock(&there.says).is_old = true;
        let old = room.remote().ask_itself("env-far", "t 1", hook_translator::ASK_ITSELF, &|| true);
        assert!(matches!(&old, Err(Problem::Other(words)) if words == t3_api::NO_SIDE_CHATS), "{:?}", old.is_ok());
    }

    /// What was done with the side chats, in order.
    fn done_aside(there: &There) -> Vec<String> {
        let commands = lock(&there.says).asked.iter().filter_map(|a| serde_json::from_str(a.strip_prefix("ws ")?).ok()).map(|mut c: Value| c["payload"].take()).collect::<Vec<Value>>();
        commands.iter().map(|c| string(c, "type").to_owned()).filter(|kind| !kind.is_empty()).collect()
    }

    fn deleted(there: &There) -> usize {
        done_aside(there).iter().filter(|kind| *kind == "thread.delete").count()
    }

    #[test]
    fn a_side_chat_is_deleted_whatever_happens() {
        let there = There::new();
        lock(&there.says).tells = true;
        let api = T3Api::at((Ipv4Addr::LOCALHOST, there.port).into(), KEY);
        let ask = |patience: u64, is_wanted: &dyn Fn() -> bool| ask_within(&api, "t 1", "How is it?", Duration::from_millis(patience), is_wanted);
        // It cannot be read.
        assert!(matches!(ask(5000, &|| true), Err(Problem::Other(_))) && deleted(&there) == 1);
        // It never answers.
        lock(&there.says).chats.insert(QUESTION.into(), chat(QUESTION, "running", vec![prompt()]));
        assert!(matches!(ask(700, &|| true), Err(Problem::Slow)) && deleted(&there) == 2);
        // Nobody looks any more.
        assert!(matches!(ask(5000, &|| false), Err(Problem::Left)) && deleted(&there) == 3);
        // The line breaks while it is begun: nobody knows whether it is there.
        lock(&there.says).breaks = true;
        assert!(matches!(ask(5000, &|| true), Err(Problem::Other(_))) && deleted(&there) == 4);
        // The line breaks while it is deleted.
        let breaks = || {
            lock(&there.says).breaks = true;
            false
        };
        assert!(matches!(ask(5000, &breaks), Err(Problem::Left)));
        soon("another try", || deleted(&there) == 6);
        // One that has no side chats has nothing to delete.
        let old = api.clone().speaking(true);
        assert!(matches!(ask_itself(&old, "t 1", "x", &|| true), Err(Problem::Other(words)) if words == t3_api::NO_SIDE_CHATS));
        assert_eq!(6, deleted(&there));
    }

    #[test]
    fn the_end_of_the_helper_waits_for_side_chats_but_not_for_long() {
        let there = There::new();
        lock(&there.says).tells = true;
        lock(&there.says).chats.insert(QUESTION.into(), chat(QUESTION, "running", vec![prompt()]));
        let (api, is_wanted) = (T3Api::at((Ipv4Addr::LOCALHOST, there.port).into(), KEY), Arc::new(Mutex::new(true)));
        let mine = is_wanted.clone();
        std::thread::spawn(move || ask_itself(&api, "t 1", "x", &|| *lock(&mine)).is_ok());
        soon("the question", || done_aside(&there).len() == 3);
        // Nobody wants it any more, and the line breaks at the first try to delete it. Side chats of other tests can be open too.
        lock(&there.says).breaks = true;
        *lock(&is_wanted) = false;
        finish(Duration::from_secs(15));
        assert_eq!(2, deleted(&there));
        let (_hangs, start) = (Open::new(), Instant::now());
        finish(Duration::from_millis(100));
        assert!((100..2000).contains(&start.elapsed().as_millis()), "{:?}", start.elapsed());
    }

    #[test]
    fn an_answer_does_not_wait_until_its_side_chat_is_gone() {
        let there = There::new();
        let said = json!({ "id": "i9", "type": "assistant_message", "status": "completed", "text": "TASK: Login fix", "startedAt": ago(1), "completedAt": ago(1), "updatedAt": ago(1) });
        lock(&there.says).chats.insert(QUESTION.into(), chat(QUESTION, "completed", vec![prompt(), said]));
        lock(&there.says).tells = true;
        lock(&there.says).deletes_slowly = true;
        let start = Instant::now();
        assert!(ask_itself(&T3Api::at((Ipv4Addr::LOCALHOST, there.port).into(), KEY), "t 1", "x", &|| true).is_ok_and(|said| said == "TASK: Login fix"));
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    }

    #[test]
    fn who_is_there_is_asked_only_if_it_is_not_known() {
        let (there, temp) = (There::new(), TempDir::new());
        lock(&there.says).tells = true;
        lock(&there.says).shell = json!({ "projects": [], "threads": [], "snapshotSequence": 1 });
        let (room, _) = connected(&there, &temp);
        let lookups = || lock(&there.says).asked.iter().filter(|a| a.starts_with("/.well-known")).count();
        let ask = || {
            let before = lookups();
            assert!(room.remote().ask_itself("env-far", "t 1", "x", &|| false).is_err());
            lookups() - before
        };
        assert_eq!(1, ask(), "nobody has a connection yet");
        room.follow_computers();
        soon("its news", || lock(&room.remote().open).contains_key("env-far"));
        assert_eq!(0, ask(), "it tells its news");
        // The key must not go to whoever has that address next.
        lock(&there.says).is_mute = true;
        lock(&there.says).environment = "env-other".into();
        soon("the end of the news", || lock(&room.remote().open).is_empty());
        let keys = || lock(&there.says).asked.iter().filter(|a| a.contains(" true ") || a.starts_with("ws ")).count();
        let before = keys();
        assert!(room.remote().ask_itself("env-far", "t 1", "x", &|| false).is_err());
        assert_eq!(before, keys());
        room.stop();
    }

    #[test]
    fn a_forgotten_side_chat_goes_without_news() {
        let (there, temp) = (There::new(), TempDir::new());
        lock(&there.says).tells = true;
        let (room, mut reader) = connected(&there, &temp);
        let mut old = thread(&format!("{QUESTION}old"), "completed");
        old["updatedAt"] = time::format(time::now() - FORGOTTEN + 2 * SECOND).into();
        lock(&there.says).shell = json!({ "projects": [], "threads": [old], "snapshotSequence": 9 });
        look(&room, &mut reader).unwrap();
        assert_eq!((0, 0), (deleted(&there), state(&room).tables.len()), "its question can still be open");
        let reader = std::cell::RefCell::new(reader);
        soon("it is gone", || {
            look(&room, &mut reader.borrow_mut()).unwrap();
            deleted(&there) == 1
        });
    }

    #[test]
    fn only_new_work_comes() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let mut old = thread("old", "completed");
        old["latestRunCompletedAt"] = ago(90_000).into();
        let mut settled = thread("settled", "completed");
        settled["settledOverride"] = "settled".into();
        lock(&there.says).shell = json!({ "threads": [old, settled, { "id": "strange" }, 5, null], "archivedThreads": "?" });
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
        let link = |text: &str| room.act(RoomAct::Link { text: text.into(), user: String::new(), password: String::new() });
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

    /// An ssh that logs in to "there" as "me", with a key or a password, and then says what our script says there.
    #[cfg(unix)]
    fn with_ssh(room: Room, temp: &TempDir, says: &str) -> Arc<Room> {
        use std::os::unix::fs::PermissionsExt;
        let file = temp.path("ssh");
        let script = format!("#!/bin/sh\nfor last; do :; done\necho \"$*\" >>{file}.log\nif [ \"$1\" = -G ]; then echo \"hostname $last\"; echo stricthostkeychecking ask; exit; fi\n\
            cat >/dev/null\n[ -n \"$CLASSROOM_SSH_SECRET\" ] && echo password >>{file}.log\n\
            case \"$* $CLASSROOM_SSH_SECRET\" in *'-l me -- 127.0.0.1 sh '|*'-l you -- 127.0.0.1 sh right') printf '{says}' ;; *) echo 'Permission denied (publickey,password).' >&2; exit 255 ;; esac\n");
        std::fs::write(&file, script).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut remote = Remote::load(Path::new(&temp.path("plugin")));
        remote.ssh = Ssh { program: Some(file.into()) };
        Arc::new_cyclic(|me| room.with_remote_for_test(remote, me.clone()))
    }

    #[cfg(unix)]
    #[test]
    fn a_name_connects_without_any_code() {
        let (there, temp) = (There::new(), TempDir::new());
        std::fs::create_dir_all(temp.path("plugin")).unwrap();
        let says = |environment: &str| format!("Welcome\\nclassroom-port {}\\nclassroom-environment {environment}\\nclassroom-code {{\"credential\":\"GOODCODE\"}}\\n", there.port);
        let new = |environment: &str| with_ssh(Room::load(Path::new(&temp.path("")), std::sync::Weak::new()), &temp, &says(environment));
        let link = |room: &Room, text: &str, user: &str, password: &str| room.act(RoomAct::Link { text: text.into(), user: user.into(), password: password.into() });
        // Nobody else gets the code, also if they answer at that port.
        let strange = new("env-other");
        assert_eq!(Some(NO_WAY), link(&strange, "me@127.0.0.1", "", ""));
        assert!(!lock(&there.says).asked.iter().any(|a| a.starts_with("/oauth")));
        strange.stop();
        let room = new("env-far");
        assert_eq!(Some(ssh::LOGIN), link(&room, "127.0.0.1", "", ""), "it wants another user name");
        assert_eq!(Some(ssh::WRONG_LOGIN), link(&room, "127.0.0.1", "you", "wrong"));
        assert_eq!(Some(ssh::WRONG_LOGIN), link(&room, "127.0.0.1", "-oX", ""));
        assert_eq!(None, link(&room, "127.0.0.1", "you", "right"));
        let known = || room.remote().find("env-far").unwrap();
        assert_eq!("", known().ssh, "a password is not kept, so it cannot do that again by itself");
        // The port that T3 Code shows is not the one of ssh.
        assert_eq!(None, link(&room, &format!("me@127.0.0.1:{}", there.port), "", ""));
        assert_eq!("me@127.0.0.1", known().ssh);
        soon("connected", || how(&room) == "Connected");
        let log = std::fs::read_to_string(temp.path("ssh.log")).unwrap();
        assert!(log.contains("BatchMode=yes") && log.contains("password") && !log.contains("right") && !log.contains("wrong") && !log.contains("-oX"));
        for file in ["plugin/computers.json", "bin/failures.txt", "failures.txt"] {
            let text = std::fs::read_to_string(temp.path(file)).unwrap_or_default();
            assert!(!text.contains("right") && !text.contains("GOODCODE"), "{file}: {text}");
        }
        // Its key ends soon.
        room.remote().change("env-far", |l| l.until = time::now() + 4 * DAY);
        room.follow_computers();
        soon("a new key", || known().until > time::now() + 20 * DAY);
        room.stop();
    }

    #[test]
    fn a_name_is_told_from_a_code() {
        let name = |typed: &str| name_in(typed).map(|t| t.text());
        for typed in ["my-server", "SERVER", "192.168.1.7", "me@pc", "MY-SERVER-1", "http://192.168.1.7:3773", "ssh me@pc", "server2024"] {
            assert!(name(typed).is_some(), "{typed}");
        }
        for typed in ["BPY3U82R5AC6", "http://192.168.1.7:3773/pair#token=ABCD1234", "192.168.1.7:3773 ABCD1234", "", "two words here", "-x"] {
            assert_eq!(None, name(typed), "{typed}");
        }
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

    fn listens(there: &There, temp: &TempDir) -> (Arc<Room>, Reader) {
        let (room, reader) = connected(there, temp);
        room.act(RoomAct::Way { on: true });
        (room, reader)
    }

    /// A long turn: the prompt is no longer among what T3 Code sends, so the title stands in for it.
    #[test]
    fn what_claude_wrote_there_is_not_what_the_person_wrote() {
        let mut all = Vec::new();
        for (status, items) in [("completed", vec![json!({ "id": "i7", "type": "assistant_message", "status": "completed", "text": "I want to rewrite the server in Go and drop the tests for good.", "startedAt": ago(9), "completedAt": ago(8) })]),
            ("running", vec![json!({ "id": "i8", "type": "command_execution", "status": "running", "input": "psql -h db.internal -U ziv shop", "startedAt": ago(9), "completedAt": null })])] {
            let (there, temp) = (There::new(), TempDir::new());
            let (room, mut reader) = listens(&there, &temp);
            set(&there, vec![(thread("t", status), chat("t", status, items))]);
            look(&room, &mut reader).unwrap();
            only(&room);
            all.extend(room.heard_for_test());
        }
        assert!(all.is_empty(), "{all:?}");
    }

    #[test]
    fn each_prompt_there_counts_once() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = listens(&there, &temp);
        set(&there, vec![(thread("t", "running"), chat("t", "running", [turn("a", "I want a parser that is fast", 400), turn("b", "I want the login page to be calm", 200)].concat()))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(1, room.heard_for_test().len());
        // The line was away, and a new reader comes. One more prompt came meanwhile.
        room.save(true).unwrap();
        let all = [turn("a", "I want a parser that is fast", 400), turn("b", "I want the login page to be calm", 200), turn("c", "I want it all in blue from now on", 20)].concat();
        set(&there, vec![(thread("t", "running"), chat("t", "running", all))]);
        look(&room, &mut Reader::new("env-far")).unwrap();
        assert_eq!(2, room.heard_for_test().len());
        let again = self::room(&temp);
        again.act(RoomAct::Way { on: true });
        look(&again, &mut Reader::new("env-far")).unwrap();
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

    /// Whoever T3 Code runs there gets a character, and it stays the same one with another AI.
    #[test]
    fn every_ai_has_a_character() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        for (n, (driver, status, seen)) in [("opencode", "running", SessionStatus::Working), ("codex", "completed", SessionStatus::Finished), ("claudeAgent", "running", SessionStatus::Working)].into_iter().enumerate() {
            let (mut shell, mut whole) = (thread("t", status), chat("t", status, vec![prompt()]));
            (shell["providerInstanceId"], shell["itemCount"], whole["providerThreads"][0]["driver"]) = (driver.into(), n.into(), driver.into());
            if n == 2 {
                (shell["latestRunId"], whole["runs"][0]["id"]) = ("r2".into(), "r2".into());
                let next = json!({ "item": { "id": "i7", "threadId": "t", "type": "user_message", "status": "completed", "text": "Now the tests", "startedAt": ago(0), "completedAt": ago(0) } });
                whole["visibleTurnItems"].as_array_mut().unwrap().push(next);
            }
            set(&there, vec![(shell, whole)]);
            look(&room, &mut reader).unwrap();
            assert_eq!(seen, only(&room).status, "{driver}");
        }
    }

    /// Closed networks can use any address and any name. The person has to say so, and for each computer again.
    #[test]
    fn a_strange_address_needs_a_second_click() {
        let temp = TempDir::new();
        let room = room(&temp);
        let link = |text: &str| room.act(RoomAct::Link { text: text.into(), user: String::new(), password: String::new() });
        // Nobody is there: these are for examples in books.
        assert_eq!(Some(NOT_NEAR), link("192.0.2.1:3773 GOODCODE"));
        assert_eq!(Some(NOT_NEAR), link("192.0.2.1:3773 GOODCODE"), "a double click is no answer");
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(Some(NOT_NEAR), link("192.0.2.2:3773 GOODCODE"), "another computer");
        let sure = |place: &str| room.remote().is_sure(&(place.into(), 3773));
        std::thread::sleep(Duration::from_millis(800));
        assert!(sure("192.0.2.2") && !sure("192.0.2.1"));
        assert_eq!(Ok(vec!["192.0.2.2:3773".parse().unwrap()]), addresses("192.0.2.2", 3773, true));
        assert_eq!(Err(NOT_NEAR), addresses("224.0.0.1", 3773, true), "this is no computer");
        assert_eq!(Some(NOT_NEAR_NAME), link("linux1.company.example:3773 GOODCODE"));
        // Kept with the link, for a new code and after a new start.
        let known = Link { environment: "e".into(), address: "192.0.2.9:3773".into(), is_confirmed: true, ..Default::default() };
        lock(&room.remote().links).all.push((known, State::Away));
        assert!(sure("192.0.2.9") && !sure("192.0.2.8"));
        assert!(serde_json::from_str::<Link>(r#"{"environment":"e"}"#).is_ok_and(|old| !old.is_confirmed));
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

    #[test]
    fn half_an_answer_is_a_broken_line_and_no_broken_chat() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        lock(&there.says).ill = Some(("threads/t/", Ill::Half));
        assert!(look(&room, &mut reader).unwrap_err().starts_with(t3_api::NOT_REACHED));
        lock(&there.says).ill = None;
        look(&room, &mut reader).unwrap();
        only(&room); // At once, and not after a minute.
    }

    /// Also if the connection ends each time: the other chats must not wait for this one.
    #[test]
    fn a_chat_that_always_breaks_does_not_stop_the_others() {
        for ill in [Ill::Half, Ill::Silent, Ill::Endless, Ill::Huge] {
            let (there, temp) = (There::new(), TempDir::new());
            let (room, mut reader) = connected(&there, &temp);
            set(&there, vec![(thread("bad", "running"), chat("bad", "running", vec![prompt()])),
                (thread("good", "running"), chat("good", "running", vec![prompt()]))]);
            lock(&there.says).ill = Some(("threads/bad/", ill));
            let looks = (0..3).map(|_| look(&room, &mut reader)).collect::<Vec<_>>();
            assert_eq!(Some(&Ok(true)), looks.last(), "{looks:?}");
            assert_eq!(Some("good"), only(&room).t3_thread.as_deref());
        }
    }

    #[test]
    fn nobody_keeps_us_waiting() {
        for ill in [Ill::Silent, Ill::Drips, Ill::Endless, Ill::Huge] {
            let there = There::new();
            lock(&there.says).ill = Some(("t3/environment", ill));
            let start = Instant::now();
            assert!(T3Api::at((Ipv4Addr::LOCALHOST, there.port).into(), "").about().is_err());
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    }

    /// T3 Code tells by itself what happens, and the list is read only once.
    #[test]
    fn news_come_at_once() {
        let (there, temp) = (There::new(), TempDir::new());
        let step = |name: &str| json!({ "id": name, "type": "command_execution", "status": "running", "input": name, "startedAt": ago(0),
            "completedAt": null });
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        {
            let mut says = lock(&there.says);
            (says.tells, says.shell["snapshotSequence"], says.shell["eventLogId"]) = (true, 7.into(), "log".into());
        }
        let room = room(&temp);
        let _page = room.enter().unwrap();
        assert_eq!(None, room.act(RoomAct::Link { text: there.link(), user: String::new(), password: String::new() }));
        soon("it comes", || !state(&room).tables.is_empty());
        soon("it wants the news", || lock(&there.says).asked.iter().any(|a| a.contains(NEWS) && a.contains(r#""afterSequence":7"#)
            && a.contains(r#""eventLogId":"log""#)));
        let mut times = Vec::new();
        for (number, name) in ["ls", "npm test", "git diff"].into_iter().enumerate() {
            let mut says = lock(&there.says);
            says.chats.insert("t".into(), chat("t", "running", vec![prompt(), step(name)]));
            // The list itself is not told about it, so this can only come from the news.
            says.news.push(json!({ "kind": "thread.patched", "sequence": 8 + number, "location": "active", "threadId": "t",
                "patch": { "itemCount": 10 + number } }));
            drop(says);
            times.push(soon(name, || state(&room).tables[0].action == name));
        }
        assert!(times.iter().min().unwrap() < &Duration::from_millis(800), "{times:?}");
        assert_eq!(1, lock(&there.says).asked.iter().filter(|a| a.starts_with("/api/orchestration/shell")).count());

        // The person takes the key back.
        lock(&there.says).is_revoked = true;
        soon("it has ended", || how(&room).starts_with("Its link has ended"));
        assert_eq!(1, state(&room).tables.len(), "as it was seen last");
        room.stop();
    }

    /// T3 Code leaves out small changes that come soon after another one.
    #[test]
    fn a_step_without_news_is_seen_too() {
        let (there, temp) = (There::new(), TempDir::new());
        let step = |name: &str| json!({ "id": name, "type": "command_execution", "status": "running", "input": name, "startedAt": ago(0),
            "completedAt": null });
        set(&there, vec![(thread("one", "running"), chat("one", "running", vec![prompt()])),
            (thread("two", "running"), chat("two", "running", vec![prompt()]))]);
        {
            let mut says = lock(&there.says);
            (says.tells, says.shell["snapshotSequence"], says.shell["threads"][1]["pendingRuntimeRequest"]) = (true, 7.into(), json!({}));
        }
        let room = room(&temp);
        let _page = room.enter().unwrap();
        room.act(RoomAct::Link { text: there.link(), user: String::new(), password: String::new() });
        soon("both come", || state(&room).tables.len() == 2);
        lock(&there.says).chats.insert("one".into(), chat("one", "running", vec![prompt(), step("npm test")]));
        soon("the step is seen", || state(&room).tables.iter().any(|s| s.action == "npm test"));
        // Whoever reads its card waits less. So many looks in a few seconds were not there before.
        let count = || lock(&there.says).asked.iter().filter(|a| a.contains("/threads/one/")).count();
        room.act(RoomAct::Viewed { key: state(&room).tables.into_iter().find(|s| s.action == "npm test").unwrap().session_id });
        let before = count();
        std::thread::sleep(AGAIN + Duration::from_millis(1500));
        assert!(count() >= before + 2, "{} looks", count() - before);
        assert_eq!(1, lock(&there.says).asked.iter().filter(|a| a.contains("/threads/two/")).count(), "whoever waits takes no steps");
        room.stop();
    }

    /// The connection stands, but nobody is there any more. Nothing says so by itself.
    #[test]
    fn who_falls_silent_does_not_answer_and_comes_back() {
        let (there, temp) = (There::new(), TempDir::new());
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        {
            let mut says = lock(&there.says);
            (says.tells, says.shell["snapshotSequence"]) = (true, 7.into());
        }
        let room = room(&temp);
        let _page = room.enter().unwrap();
        room.act(RoomAct::Link { text: there.link(), user: String::new(), password: String::new() });
        soon("it is connected", || how(&room) == "Connected" && lock(&there.says).asked.iter().any(|a| a.contains("Ping")));
        {
            let mut says = lock(&there.says);
            (says.is_mute, says.ill) = (true, Some(("/", Ill::Silent)));
        }
        soon("it is away", || how(&room).starts_with("Does not answer"));
        assert_eq!(1, state(&room).tables.len(), "as it was seen last");
        {
            // It has gone on meanwhile.
            let mut says = lock(&there.says);
            (says.is_mute, says.ill) = (false, None);
            let mut shell = thread("t", "completed");
            shell["itemCount"] = 9.into();
            (says.shell["threads"], says.shell["snapshotSequence"]) = (json!([shell]), 20.into());
            says.chats.insert("t".into(), chat("t", "completed", vec![prompt()]));
        }
        soon("it is back", || how(&room) == "Connected" && state(&room).tables[0].status == SessionStatus::Finished);
        room.stop();
    }

    /// A T3 Code that does not tell anything by itself is asked again and again, as before.
    #[test]
    fn without_news_we_ask() {
        let (there, temp) = (There::new(), TempDir::new());
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        lock(&there.says).shell["snapshotSequence"] = 7.into();
        let room = room(&temp);
        let _page = room.enter().unwrap();
        room.act(RoomAct::Link { text: there.link(), user: String::new(), password: String::new() });
        soon("it comes", || !state(&room).tables.is_empty());
        let mut done = thread("t", "completed");
        done["itemCount"] = 9.into();
        set(&there, vec![(done, chat("t", "completed", vec![prompt()]))]);
        soon("it is done", || state(&room).tables[0].status == SessionStatus::Finished);
        assert_eq!(1, lock(&there.says).asked.iter().filter(|a| a.starts_with("/ws")).count(), "not again and again");
        room.stop();
    }

    #[test]
    fn a_list_follows_what_is_told() {
        let mut shell = json!({ "eventLogId": "log", "snapshotSequence": 1, "projects": [{ "id": "p" }],
            "threads": [{ "id": "a", "status": "running" }, { "id": "b" }] });
        let mut tell = |change: Value| (take_in(&mut shell, &change), shell["snapshotSequence"].as_i64(), shell["threads"].clone());
        assert_eq!((true, Some(2), json!([{ "id": "a", "status": null, "itemCount": 5 }, { "id": "b" }])),
            tell(json!({ "kind": "thread.patched", "sequence": 2, "location": "active", "threadId": "a",
                "patch": { "status": null, "itemCount": 5 } })));
        assert_eq!((true, Some(3), json!([{ "id": "a", "title": "x" }, { "id": "b" }])),
            tell(json!({ "kind": "thread.updated", "sequence": 3, "location": "active", "thread": { "id": "a", "title": "x" } })));
        assert_eq!((true, Some(4), json!([{ "id": "b" }])),
            tell(json!({ "kind": "thread.removed", "sequence": 4, "location": "active", "threadId": "a" })));
        assert_eq!((true, Some(5), json!([{ "id": "b" }, { "id": "c" }])),
            tell(json!({ "kind": "thread.updated", "sequence": 5, "location": "active", "thread": { "id": "c" } })));
        assert_eq!((true, Some(6), json!([{ "id": "c" }])),
            tell(json!({ "kind": "thread.updated", "sequence": 6, "location": "archive", "thread": { "id": "b" } })));
        assert_eq!((true, Some(7), json!([{ "id": "c" }])), tell(json!({ "kind": "cursor", "sequence": 7 })));
        assert_eq!((true, Some(7), json!([{ "id": "c" }])),
            tell(json!({ "kind": "snapshot", "snapshot": { "threads": [] }, "resolvedRepositoryIdentityRoots": ["/x"] })));
        // Then the list is read again.
        for strange in [json!({ "kind": "snapshot-required" }), json!({ "kind": "thread.patched", "threadId": "nobody", "patch": {} }),
            json!({ "kind": "thread.patched", "threadId": "c", "patch": 5 }), json!({ "kind": "new" }), json!(null), json!([1])] {
            assert!(!tell(strange.clone()).0, "{strange}");
        }
        assert_eq!((true, Some(9), json!([{ "id": "z" }])),
            tell(json!({ "kind": "snapshot", "snapshot": { "snapshotSequence": 9, "threads": [{ "id": "z" }] } })));
        for mut nonsense in [json!(null), json!([]), json!({}), json!({ "threads": 5 }), json!({ "threads": [null, 5] })] {
            assert!(!take_in(&mut nonsense, &json!({ "kind": "thread.patched", "threadId": "a", "patch": {} })));
        }
    }

    /// Seven of eight computers accept the call and say nothing.
    #[test]
    fn who_hangs_delays_nobody() {
        let (there, temp) = (There::new(), TempDir::new());
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        let hanging: Vec<TcpListener> = (0..7).map(|_| TcpListener::bind("127.0.0.1:0").unwrap()).collect();
        let link = |name: &str, port: u16| Link { environment: name.into(), label: "same name".into(), address: format!("127.0.0.1:{port}"),
            key: KEY.into(), until: Time::MAX, ..Default::default() };
        let mut links: Vec<Link> = hanging.iter().enumerate().map(|(n, l)| link(&format!("env-{n}"), l.local_addr().unwrap().port())).collect();
        links.push(link("env-far", there.port));
        std::fs::create_dir_all(temp.path("plugin")).unwrap();
        std::fs::write(temp.path("plugin/computers.json"), serde_json::to_string(&links).unwrap()).unwrap();
        let room = room(&temp);
        room.follow_computers();
        let time = soon("the good one comes", || !state(&room).tables.is_empty());
        assert!(time < Duration::from_millis(2500), "{time:?}");
        soon("the others are away", || state(&room).computers.iter().filter(|c| c.state.starts_with("Does not answer")).count() == 7);
        assert_eq!("Connected", state(&room).computers[7].state);
        assert_eq!(7, state(&room).computers.iter().filter(|c| c.away).count());
        // The code of a new one is not used up in vain.
        let ninth = There::new();
        lock(&ninth.says).environment = "env-ninth".into();
        assert_eq!(Some(TOO_MANY), room.act(RoomAct::Link { text: ninth.link(), user: String::new(), password: String::new() }));
        assert!(!lock(&ninth.says).asked.iter().any(|a| a.starts_with("/oauth")));
        room.stop();
    }

    /// The router gave the computer another address, but its name still leads there.
    #[test]
    fn who_moved_is_found_by_name() {
        let (there, temp) = (There::new(), TempDir::new());
        let room = room(&temp);
        room.remote().link(&there.link().replace("127.0.0.1", "localhost"), "", "").unwrap();
        room.remote().change("env-far", |link| {
            assert_eq!(format!("localhost:{}", there.port), link.place);
            link.address = "127.0.0.1:1".into();
        });
        assert_eq!(Ok(false), look(&room, &mut Reader::new("env-far")));
        assert_eq!(format!("127.0.0.1:{}", there.port), room.remote().find("env-far").unwrap().address);
    }

    /// The line breaks when T3 Code has the words, but has not said so yet. It gets them again under the same name, and takes that only once.
    #[test]
    fn a_word_arrives_once_if_the_line_breaks() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        look(&room, &mut reader).unwrap();
        for id in ["mark", ""] {
            {
                let mut says = lock(&there.says);
                (says.tells, says.breaks) = (true, true);
                says.asked.clear();
            }
            assert_eq!(None, room.act(RoomAct::Say { key: only(&room).key().to_owned(), text: "Go on".into(), id: id.into(), brief: false, stop: false }));
            let sent: Vec<String> = lock(&there.says).asked.iter().filter(|a| a.contains("dispatchCommand")).cloned().collect();
            assert_eq!((2, &sent[0]), (sent.len(), &sent[1]));
        }
        // Without a line, the person hears that nothing was sent.
        lock(&there.says).environment = "somebody-else".into();
        assert!(room.act(RoomAct::Say { key: only(&room).key().to_owned(), text: "Go on".into(),
            id: "x".into(), brief: false, stop: false }).is_some_and(|words| words.contains("Nothing was sent")));
    }

    /// The first look that finds its question also finds what it wrote just before.
    #[test]
    fn who_asks_there_has_also_said_something() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        look(&room, &mut reader).unwrap();
        let says = json!({ "id": "m1", "type": "assistant_message", "status": "completed", "text": "I clean up first.", "startedAt": ago(5), "completedAt": ago(5), "updatedAt": ago(5) });
        let asks = json!({ "id": "q1", "type": "approval_request", "requestKind": "command", "prompt": "rm old", "status": "waiting", "startedAt": ago(4), "completedAt": null, "updatedAt": ago(4) });
        let steer = json!({ "id": "i2", "type": "user_message", "inputIntent": "steer", "status": "completed", "text": "Please leave the folder with the pictures alone", "startedAt": ago(6), "completedAt": ago(6) });
        let mut shell = thread("t", "running");
        shell["itemCount"] = 4.into();
        set(&there, vec![(shell, chat("t", "running", vec![prompt(), steer, says, asks]))]);
        look(&room, &mut reader).unwrap();
        let one = only(&room);
        assert_eq!((SessionStatus::NeedsYou, "I clean up first.", "Make the search faster"), (one.status, &*one.said, &*one.task));
    }

    /// Its clock is five hours behind, and somebody sets it while we are connected.
    #[test]
    fn a_clock_can_be_set_at_any_time() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let ask = |id: &str, words: &str, seconds: i64| json!({ "id": id, "type": "user_message", "status": "completed", "text": words,
            "startedAt": ago(seconds), "completedAt": ago(seconds) });
        lock(&there.says).behind = 5 * 3600 * SECOND;
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![ask("a", "First", 5 * 3600 + 10)]))]);
        let link = room.remote().find("env-far").unwrap();
        let (api, clock) = room.remote().reach(&link).unwrap();
        reader.look(&room, &link, &api, clock).unwrap();
        let began = |room: &Room| (time::now() - only(room).task_sent_at) / SECOND;
        assert!((9..14).contains(&began(&room)), "{}", began(&room));
        lock(&there.says).behind = 0;
        let mut shell = thread("t", "running");
        shell["itemCount"] = 9.into();
        set(&there, vec![(shell, chat("t", "running", vec![ask("a", "First", 5 * 3600 + 10), ask("b", "Second", 3)]))]);
        // On the same connection.
        reader.look(&room, &link, &api, clock).unwrap();
        assert_eq!("Second", only(&room).task);
        assert!((2..7).contains(&began(&room)), "{}", began(&room));
    }

    /// After a weekend there can be hundreds of chats. The one that asks comes first.
    #[test]
    fn who_needs_the_person_is_seen_first() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let mut all: Vec<(Value, Value)> = (0..400).map(|n| (thread(&format!("t{n}"), "completed"),
            chat(&format!("t{n}"), "completed", vec![prompt()]))).collect();
        (all[200].0["status"], all[300].0["status"], all[300].0["pendingRuntimeRequest"]) = ("running".into(), "waiting".into(), json!({}));
        set(&there, all);
        lock(&there.says).asked.clear();
        look(&room, &mut reader).unwrap();
        let asked = lock(&there.says).asked.clone();
        assert!(asked[2].contains("/t300/") && asked[3].contains("/t200/"), "{:?}", &asked[..5]);
        assert_eq!(402, asked.len(), "each only once");
    }

    #[test]
    fn a_full_disk_is_no_secret() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, _) = connected(&there, &temp);
        // Nobody can write a file where a folder is.
        std::fs::remove_file(temp.path("plugin/computers.json")).unwrap();
        std::fs::create_dir_all(temp.path("plugin/computers.json/x")).unwrap();
        assert_eq!(Some(NOT_FORGOTTEN), room.act(RoomAct::Unlink { key: "env-far".into() }));
        assert!(state(&room).computers.is_empty());
        assert_eq!(Some(NOT_SAVED), room.act(RoomAct::Link { text: there.link(), user: String::new(), password: String::new() }));
        room.stop();
    }

    #[test]
    fn a_turn_that_ended_between_list_and_chat_is_over() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        set(&there, vec![(thread("t", "running"), chat("t", "running", vec![prompt()]))]);
        look(&room, &mut reader).unwrap();
        // The list still says that it works when the chat itself is over already.
        let mut shell = thread("t", "running");
        shell["itemCount"] = 4.into();
        let whole = chat("t", "completed", vec![prompt()]);
        set(&there, vec![(shell, whole.clone())]);
        look(&room, &mut reader).unwrap();
        for _ in 0..3 {
            let mut done = thread("t", "completed");
            done["itemCount"] = 4.into();
            set(&there, vec![(done, whole.clone())]);
            look(&room, &mut reader).unwrap();
        }
        assert_eq!(SessionStatus::Finished, only(&room).status);
    }

    #[test]
    fn a_new_prompt_between_list_and_chat_is_work() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let mut whole = chat("t", "completed", vec![prompt()]);
        whole["visibleTurnItems"].as_array_mut().unwrap().push(json!({ "item": { "id": "i2", "threadId": "t", "type": "user_message", "status": "completed", "text": "Now fix the login page", "startedAt": ago(0), "completedAt": ago(0) } }));
        whole["runs"].as_array_mut().unwrap().push(json!({ "id": "r2", "status": "running" }));
        // The list is a moment older than the chat.
        set(&there, vec![(thread("t", "completed"), whole.clone())]);
        look(&room, &mut reader).unwrap();
        let mut shell = thread("t", "running");
        shell["latestRunId"] = "r2".into();
        for _ in 0..3 {
            set(&there, vec![(shell.clone(), whole.clone())]);
            look(&room, &mut reader).unwrap();
        }
        assert_eq!((SessionStatus::Working, "Now fix the login page"), (only(&room).status, &*only(&room).task));
    }

    #[test]
    fn who_is_archived_leaves_the_sofa() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        lock(&there.says).tells = true;
        let whole = chat("t", "completed", vec![prompt()]);
        set(&there, vec![(thread("t", "completed"), whole.clone())]);
        look(&room, &mut reader).unwrap();
        assert_eq!(None, room.act(RoomAct::Dismiss { key: only(&room).key().to_owned() }));
        let mut settled = thread("t", "completed");
        settled["settledOverride"] = "settled".into();
        set(&there, vec![(settled, whole)]);
        look(&room, &mut reader).unwrap();
        assert_eq!(1, state(&room).sofa.len());
        // Archived or deleted there: no longer in the list.
        set(&there, vec![]);
        look(&room, &mut reader).unwrap();
        assert_eq!(0, state(&room).sofa.len());
    }

    /// Its clock is a minute behind, and the helper starts again.
    #[test]
    fn a_start_of_the_helper_does_not_wake_the_sofa() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        (lock(&there.says).tells, lock(&there.says).behind) = (true, 60 * SECOND);
        let mut shell = thread("t", "completed");
        shell["latestRunCompletedAt"] = ago(70).into();
        let whole = chat("t", "completed", turn("a", "Write", 80));
        set(&there, vec![(shell.clone(), whole.clone())]);
        while time::now() % SECOND > 100 { std::thread::sleep(Duration::from_millis(5)); }
        look(&room, &mut reader).unwrap();
        room.act(RoomAct::Dismiss { key: only(&room).key().to_owned() });
        assert_eq!(1, state(&room).sofa.len());
        room.save(true).unwrap();
        while time::now() % SECOND < 800 { std::thread::sleep(Duration::from_millis(5)); }
        let again = self::room(&temp);
        look(&again, &mut Reader::new("env-far")).unwrap();
        assert_eq!((0, 1), (state(&again).tables.len(), state(&again).sofa.len()));
    }

    #[test]
    fn a_link_card_that_the_person_passed_by_is_over() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let card = json!({ "id": "l1", "type": "link_request", "status": "waiting", "startedAt": ago(20), "completedAt": null, "updatedAt": ago(20) });
        let mut shell = thread("t", "completed");
        shell["pendingRuntimeRequest"] = json!({ "id": "l1", "kind": "user_input" });
        set(&there, vec![(shell, chat("t", "completed", vec![prompt(), card.clone()]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::NeedsYou, only(&room).status);
        let next = json!({ "id": "i2", "type": "user_message", "status": "completed", "text": "Forget it, fix the page", "startedAt": ago(5), "completedAt": ago(5) });
        let mut shell = thread("t", "completed");
        shell["itemCount"] = 9.into();
        set(&there, vec![(shell, chat("t", "completed", vec![prompt(), card, next]))]);
        look(&room, &mut reader).unwrap();
        assert_eq!(SessionStatus::Finished, only(&room).status);
    }

    #[test]
    fn an_agent_that_works_for_long_is_still_there() {
        for (status, minutes) in [("completed", 29), ("completed", 31), ("running", 31)] {
            let (there, temp) = (There::new(), TempDir::new());
            let (room, mut reader) = connected(&there, &temp);
            let agent = json!({ "id": "a1", "type": "subagent", "origin": "provider_native", "status": "running", "title": "Check the levels", "startedAt": ago(minutes * 60), "completedAt": null, "updatedAt": ago(5) });
            let mut start = prompt();
            start["startedAt"] = ago(minutes * 60 + 5).into();
            let mut shell = thread("t", status);
            shell["runningSubagentCount"] = 1.into();
            if status == "completed" { shell["latestRunCompletedAt"] = ago(minutes * 60 - 5).into(); }
            set(&there, vec![(shell, chat("t", status, vec![start, agent]))]);
            look(&room, &mut reader).unwrap();
            assert_eq!(1, only(&room).crew_at(time::now()).len(), "{status} {minutes}");
            assert_eq!(SessionStatus::Working, only(&room).status_at(time::now()), "{status} {minutes}");
        }
    }

    #[test]
    fn a_command_in_the_background_is_no_end() {
        let (there, temp) = (There::new(), TempDir::new());
        let (room, mut reader) = connected(&there, &temp);
        let load = || json!([{ "taskId": "b1", "kind": "command", "description": "Download the model" }]);
        let wrote = |id: &str, text: &str, at: i64| json!({ "id": id, "type": "assistant_message", "status": "completed", "text": text, "startedAt": ago(at), "completedAt": ago(at) });
        let first = || vec![prompt(), wrote("m0", "STEPS: Download model (needed) > Write docs (for users) > Run tests (to be sure)", 9), wrote("m1", "a", 8), wrote("m2", "b", 7), wrote("m3", "c", 6)];
        // While it works, only the chat itself knows of the command.
        let mut busy = chat("t", "running", first());
        busy["providerThreads"] = json!([{ "id": "pt", "pendingBackgroundTasks": load() }]);
        set(&there, vec![(thread("t", "running"), busy.clone())]);
        look(&room, &mut reader).unwrap();
        let states = || only(&room).steps(time::now()).into_iter().map(|s| s.state).collect::<Vec<_>>();
        assert_eq!((vec![StepState::Now, StepState::Next, StepState::Next], 1), (states(), only(&room).jobs.len()), "also from a message long ago");
        // Its next step, in the middle of the turn
        let items = [first(), vec![wrote("m4", "STEP: Write docs", 3)]].concat();
        let mut shell = thread("t", "running");
        shell["itemCount"] = 7.into();
        let mut busy = chat("t", "running", items.clone());
        busy["providerThreads"] = json!([{ "id": "pt", "pendingBackgroundTasks": load() }]);
        set(&there, vec![(shell, busy)]);
        look(&room, &mut reader).unwrap();
        assert_eq!(vec![StepState::Background, StepState::Now, StepState::Next], states());
        // The turn ends, and it waits.
        let items = [items, vec![wrote("m5", "I'm waiting for the download to finish.", 2)]].concat();
        let mut shell = thread("t", "completed");
        (shell["itemCount"], shell["pendingBackgroundTasks"]) = (8.into(), load());
        set(&there, vec![(shell, chat("t", "completed", items.clone()))]);
        look(&room, &mut reader).unwrap();
        let one = only(&room);
        assert_eq!((SessionStatus::Working, true, "Waiting for a command", "Download the model"), (one.status, one.is_waiting(time::now()), &*one.activity, &*one.jobs[0].words));
        assert_eq!(vec![StepState::Background, StepState::Now, StepState::Next], states());
        // Somebody has stopped the command, and Claude says nothing more.
        let mut shell = thread("t", "completed");
        shell["itemCount"] = 9.into();
        set(&there, vec![(shell, chat("t", "completed", items))]);
        look(&room, &mut reader).unwrap();
        assert_eq!((SessionStatus::Finished, 0, vec![StepState::Done, StepState::Done, StepState::Next]), (only(&room).status, only(&room).jobs.len(), states()));
    }

    /// With a real server of T3 Code, of any version. REAL_LINK is a pairing link, and its chat "t1" belongs to a made-up Claude that no model is behind:
    /// it asks for a permission after "PERMIT", asks a question after "QUESTION", uses tools after "TOOLS" and breaks after "FAIL".
    #[test]
    #[ignore = "needs a server of T3 Code"]
    fn real() {
        use super::super::asked::{Asked, Way as To};
        use classroom_core::room_state::Reply;
        let temp = TempDir::new();
        let room = room(&temp);
        assert_eq!(Ok(()), room.remote().link(&std::env::var("REAL_LINK").unwrap(), "", ""));
        let environment = room.remote().list()[0].id.clone();
        let link = room.remote().find(&environment).unwrap();
        let mut reader = Reader::new(&environment);
        let (api, clock) = room.remote().reach(&link).unwrap();
        let mut way = Way { api, clock, news: None, shell: Value::Null };
        let api = || room.remote().api(&environment).unwrap().unwrap();
        let mut until = |what: &str, is_so: &dyn Fn(&RoomState) -> bool| {
            let start = Instant::now();
            loop {
                reader.go_on(&room, &link, &mut way).unwrap();
                let now = state(&room);
                if is_so(&now) {
                    let all = [now.tables, now.sofa].concat();
                    let one = all.iter().find(|s| s.t3_thread.as_deref() == Some("t1"));
                    println!("{what}: {:?}, news: {}", one.map(|s| (s.status, &s.task, &s.action, &s.said, &s.activity)), way.news.is_some());
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(15), "{what}: {:?}", now.tables);
                match way.news.as_mut().map(|(news, _)| news.wait(A_BIT, QUIET[0])) {
                    Some(Ok(values)) => if !values.iter().all(|value| take_in(&mut way.shell, value)) { way.shell = Value::Null },
                    Some(Err(why)) => panic!("{why:?}"),
                    None => std::thread::sleep(A_BIT),
                }
            }
        };
        let is = |status: SessionStatus, task: &'static str| move |now: &RoomState| now.tables.iter().any(|s| s.status == status && s.task == task);
        let say = |words: &str| plugin_t3::say_to(&api(), "t1", words, "", false).unwrap();
        plugin_t3::say_to(&api(), "t1", "Hello there", "7", false).unwrap();
        plugin_t3::say_to(&api(), "t1", "Hello there", "7", false).unwrap();
        until("finished", &is(SessionStatus::Finished, "Hello there"));
        let asked = Asked::default();
        let show = || serde_json::from_str::<Value>(&asked.show("k", "t1", &To::There(api())).unwrap().unwrap()).unwrap();
        let answer = |id: &Value, how: (Option<bool>, &[Reply])| {
            let done = asked.answer("k", "t1", &To::There(api()), id.as_str().unwrap(), how, &|words| println!("log: {words}"));
            println!("answered: {:?}", done.map(|done| done.words));
        };
        for allow in [true, false] {
            say("PERMIT it");
            until("permission", &is(SessionStatus::NeedsYou, "PERMIT it"));
            println!("settled while it waits: {:?}", plugin_t3::settle_to(&api(), "t1"));
            let card = show();
            println!("card: {card}");
            answer(&card["id"], (Some(allow), &[]));
            until("after the answer", &is(SessionStatus::Finished, "PERMIT it"));
        }
        say("QUESTION");
        until("question", &is(SessionStatus::NeedsYou, "QUESTION"));
        let card = show();
        println!("card: {card}");
        answer(&card["id"], (None, &[Reply { picked: vec![1], own: String::new() }]));
        until("after the answer", &is(SessionStatus::Finished, "QUESTION"));
        say("TOOLS");
        until("tools", &is(SessionStatus::Finished, "TOOLS"));
        println!("{:?}", state(&room).tables.iter().map(|s| (&s.plan, &s.trail)).collect::<Vec<_>>());
        say("FAIL");
        until("failed", &|now| now.tables.iter().any(|s| s.task == "FAIL" && !matches!(s.status, SessionStatus::Working | SessionStatus::Finished)));
        say("Hello again");
        until("goes on", &is(SessionStatus::Finished, "Hello again"));
        println!("by the way: {:?}", plugin_t3::ask_to(&api(), "t1", "Which port?", "9"));
        room.remote().set_state(&environment, State::Connected);
        println!("question about the program: {:?}", room.remote().answer("What is this?", &crate::guide::HELP, &|| true).map(|a| a.map_err(|_| "failed")));
        println!("settled: {:?}", plugin_t3::settle_to(&api(), "t1"));
        until("on the sofa", &|now| !now.tables.iter().any(|s| s.t3_thread.as_deref() == Some("t1")));
    }

    /// A real Claude that works there tells about its own work. REAL_LINK is a pairing link. This uses a few tokens.
    #[test]
    #[ignore = "needs a server of T3 Code and a Claude"]
    fn real_itself() {
        let temp = TempDir::new();
        let room = room(&temp);
        assert_eq!(Ok(()), room.remote().link(&std::env::var("REAL_LINK").unwrap(), "", ""));
        room.act(classroom_core::room_state::RoomAct::Monitoring { on: true });
        let _page = room.enter().unwrap();
        room.follow_computers();
        let start = Instant::now();
        loop {
            room.ask_themselves();
            let now = state(&room);
            if let Some(s) = now.tables.first().filter(|s| !s.tip.is_empty()) {
                let steps: Vec<_> = s.steps(time::now()).into_iter().map(|p| (p.words, p.state)).collect();
                println!("after {:?}: {:?}", start.elapsed(), (s.status, &s.task_name, &s.action, &s.blocker, &s.tip, steps, now.tables.len()));
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(50), "{:?} {}", now.tables, std::fs::read_to_string(temp.path("reporter.log")).unwrap_or_default());
            std::thread::sleep(A_BIT);
        }
    }

    /// The same with the T3 Code of this computer, started as its desktop app does. T3CODE_HOME is its home.
    #[test]
    #[ignore = "needs a T3 Code"]
    fn real_here() {
        use super::super::asked::{Asked, Way as To};
        let home = local_files::t3_home();
        println!("for the room itself: {:?}", T3Api::connect(&home).map(|api| api.is_some()));
        assert_eq!((Ok(()), Ok(())), (plugin_t3::say("t1", "PERMIT it", "7", false), plugin_t3::say("t1", "PERMIT it", "7", false)));
        let (asked, to) = (Asked::default(), To::Here { session: "s".into(), folders: Vec::new() });
        let card = std::cell::RefCell::new(None);
        soon("the question", || {
            card.replace(asked.show("k", "t1", &to).unwrap());
            card.borrow().is_some()
        });
        let card = card.into_inner();
        println!("card: {card:?}");
        let id = serde_json::from_str::<Value>(&card.unwrap()).unwrap()["id"].as_str().unwrap().to_owned();
        println!("answered: {:?}", asked.answer("k", "t1", &to, &id, (Some(true), &[]), &|words| println!("log: {words}")).map(|done| done.words));
        soon("the end", || plugin_t3::settle(&home, "t1").is_ok());
        println!("by the way: {:?}", plugin_t3::ask(&home, "t1", "Which port?", "9"));
    }
}
