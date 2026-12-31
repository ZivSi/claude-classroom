//! The classroom's place inside T3 Code, which has no plugins. So this uses what T3 Code offers everybody:
//! - an action "Classroom" in every project, which opens the page in the browser panel beside the chat. It is one entry in T3 Code's
//!   settings.json, which T3 Code's own command writes in the same way while the server runs;
//! - in the desktop app, a pinned thread "Classroom" at the top of the list, which holds the page in its browser panel. It never
//!   starts Claude. T3 Code forgets the tabs of its browser at each start, so `Keeper` puts this one back. Nor can T3 Code forbid to settle,
//!   archive, snooze, unpin or move a single thread, so `Keeper` takes that back at once. If the person deletes it, it makes a new one: only a removal takes it away;
//! - a theme, T3 Code's own look with a soft blue Classroom entry. It rests on T3 Code's documented custom CSS. With it, the empty chat of
//!   our thread is one big button that opens the page, and the page gets the whole window beside the list.
//!
//! The thread needs a way into T3 Code that can change. If it does, the action remains.

use crate::files::{lock_file, write_file};
use crate::json::{decode, is_name, Json};
use crate::plugin::{self, PORTS};
use crate::process::ProcessId;
use crate::t3_api::{self, T3Api};
use crate::{fingerprint, local_files, t3_threads};
use classroom_core::{time, Aside, Session};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// T3 Code would call an action that the person names "Classroom" just "classroom".
const ACTION: &str = "claude-classroom";
const ACTIONS: &str = "defaultProjectScripts";
/// Every action runs a command in a terminal. This one closes it again, in all shells.
const COMMAND: &str = "exit";

/// The name of our thread, alone or with news after it. The colours in the theme follow the words of `title`.
const TITLE: &str = "Classroom";
const RENAME: &str = "thread.metadata.update";

pub fn title(waiting: usize, stopped: usize, finished: usize) -> String {
    match (waiting, stopped, finished) {
        (0, 0, 0) => TITLE.into(),
        (0, 0, n) => format!("{TITLE} · {n} finished"),
        (0, n, _) => format!("{TITLE} · {n} stopped"),
        (n, m, _) if n + m == 1 => format!("{TITLE} · 1 needs you"),
        (n, m, _) => format!("{TITLE} · {} need you", n + m),
    }
}

/// T3 Code gives this title to each thread at the moment of its deletion.
const DELETED_TITLE: &str = "Deleted thread";

/// Another one is from the person, and stays, also "Classroom · my own". That of a deleted thread is nobody's: an older version gave it to the next one.
fn is_our_title(title: &str) -> bool {
    if title == DELETED_TITLE {
        return true;
    }
    let Some(news) = title.strip_prefix(TITLE) else { return false };
    let news = news.strip_prefix(" · ").and_then(|news| news.split_once(' '));
    let is_news = |(count, what): (&str, &str)| count.parse::<usize>().is_ok() && ["needs you", "need you", "stopped", "finished"].contains(&what);
    title == TITLE || news.is_some_and(is_news)
}

const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="1" y="1" width="30" height="30" rx="7" fill="#7FB0F2" stroke="#FFD34D" stroke-width="2"/>
<path d="M16 4v6" stroke="#10243F" stroke-width="2.5"/><circle cx="16" cy="4.5" r="2.5" fill="#10243F"/>
<rect x="5" y="9" width="22" height="17" rx="6" fill="#fff" stroke="#10243F" stroke-width="2.5"/>
<circle cx="11.5" cy="17.5" r="2.5" fill="#10243F"/><circle cx="20.5" cy="17.5" r="2.5" fill="#10243F"/></svg>
"##;

/// T3 Code's own look, light and dark, where only our entry and our thread differ. T3 Code forgets which theme the person had when it
/// gets another one, so `set_look` is only for somebody who said yes.
const THEME: &str = "claude-classroom";
const DEFAULT_THEME: &str = "defaultTheme";
/// T3 Code changes its look when this does, so also if the theme is the same as before.
const DEFAULT_THEME_AT: &str = "defaultThemeSetAt";
const THEME_NAME: &str = "T3 Code + Classroom";
const ROOM_FILE: &str = "t3-room.json";
/// A command with this id was refused before.
const REJECTED: &str = "previously rejected";
const NO_PROJECT: &str = "T3 Code did not make the project.";
const NOT_KEPT: &str = "T3 Code did not keep the thread.";
/// Before 0.0.28. The page works there only in a browser.
const NO_PANEL: &str = "This version of T3 Code has no browser panel, so the classroom cannot be in it. Update T3 Code, and \"Classroom\" appears there by itself. \
    Until then, open the page above in a browser.";
const THEME_CSS: &str = include_str!("plugin_t3.css");

/// What we made in T3 Code.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
struct Room {
    /// Of both the project and the thread. T3 Code never takes an id a second time, so each installation has a new one.
    id: String,
    /// From then on, something of it can be in T3 Code, even if the computer stopped halfway.
    is_begun: bool,
    /// From then on it is only made again, as a new one, if the person deletes it.
    is_made: bool,
    /// So many in a row were made again without T3 Code ever showing one of them.
    #[serde(default)]
    lost: u32,
    /// The person's own name for the thread, or empty. The next one gets it too, if this one is deleted.
    #[serde(default)]
    name: String,
}

/// Then something is wrong there, and no more are made until the next installation: or there would be more and more of them.
const MOST_LOST: u32 = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shown {
    InList,
    /// The desktop app does not run.
    Later,
    /// Nothing of ours is to be there.
    Gone,
}

pub struct Place {
    t3_home: PathBuf,
    /// Our own folder.
    state_dir: PathBuf,
}

/// Shows the page in T3 Code. Doing it again only changes the address. The answer is for the person, and never says that the entry is there or will
/// come if something is in its way.
pub fn place(url: &str) -> Result<String, String> {
    let Ok(place) = here() else {
        // `Keeper` does the rest as soon as T3 Code is there.
        let place = Place { t3_home: local_files::t3_home(), state_dir: state_dir() };
        place.want()?;
        return Err(NO_T3.into());
    };
    place.place(url).map_err(|why| place.with_version(&why))
}

const NO_T3: &str = "T3 Code was not found on this computer. Install it and open it once, then \"Classroom\" appears there by itself.";

/// What the person can do as long as the entry cannot be in the list.
const MEANWHILE: &str = "It is tried again and again by itself. Until then, click \"Classroom\" in the details of any thread in T3 Code, or open the page above in a browser.";
/// There, T3 Code knows neither our thread nor our action.
const MEANWHILE_NOWHERE: &str = "Until then, open the page above in a browser.";
/// A window that only shows other computers has no server here that could keep our thread.
const LOCAL_OFF: &str = "\"Local environment\" is off in the settings of T3 Code, and the classroom needs it. Search for it in T3 Code's Settings and switch it on. \
    The Claudes on other computers stay as they are.";
const ONLY_WSL: &str = "T3 Code runs only in WSL here, where the classroom cannot add its entry.";
const UNREACHABLE: &str = "T3 Code runs, but the classroom gets no answer from it. Perhaps a virus scanner or a firewall blocks that.";

pub const NOT_OPEN: &str = "T3 Code is not open.";

/// Whether the entry is in the list, and if not, why. For the person, and changes nothing. `helper_runs`: only then it comes by itself.
pub fn whereabouts(helper_runs: bool) -> String {
    here().map_or_else(|_| NO_T3.into(), |place| place.whereabouts(helper_runs))
}

/// Takes everything away that `place` made. The answer is for the person.
pub fn unplace() -> Result<String, String> {
    here()?.unplace()
}

/// Whether T3 Code was told to use our theme. The person can have chosen another one since then.
pub fn has_look() -> Result<bool, String> {
    here()?.has_look()
}

/// What `t3 theme set` does: every window of T3 Code changes to it once, now or at its next start, and stays light or dark as it is.
pub fn set_look(on: bool) -> Result<(), String> {
    here()?.set_look(on)
}

/// Whether something of it can still be in T3 Code.
pub fn is_placed(state_dir: &Path) -> bool {
    state_dir.join(ROOM_FILE).exists()
}

/// Whether this is the thread that holds the page.
pub fn is_home(state_dir: &Path, thread: &str) -> bool {
    Place { t3_home: PathBuf::new(), state_dir: state_dir.into() }.room().is_some_and(|room| room.id == thread)
}

/// Leads to that thread.
pub fn home_link(state_dir: &Path) -> Option<String> {
    let room = Place { t3_home: PathBuf::new(), state_dir: state_dir.into() }.room()?;
    let (environment, thread) = local_files::t3_place_of(&room.id)?;
    Session { t3_environment: Some(environment), t3_thread: Some(thread), ..Session::default() }.t3_link()
}

/// Writes into a chat for the person, as the windows of T3 Code do. Who works gets it at once, and who has finished begins again.
/// `mark`: the same one when the same answer is sent again, because the first attempt can have arrived without our knowing it.
pub fn say(thread: &str, words: &str, mark: &str, stops: bool) -> Result<(), String> {
    say_at(&local_files::t3_home(), thread, words, mark, stops)
}

fn say_at(t3_home: &Path, thread: &str, words: &str, mark: &str, stops: bool) -> Result<(), String> {
    say_to(&T3Api::connect(t3_home)?.ok_or(NOT_OPEN)?, thread, words, mark, stops)
}

/// The same on any computer. `stops`: T3 Code stops the command first. Up to 0.0.45, Claude reads a message only after its command,
/// and one that hangs never ends. Newer ones move the command into the background.
pub fn say_to(api: &T3Api, thread: &str, words: &str, mark: &str, stops: bool) -> Result<(), String> {
    let say = |id: &str| {
        let mut say = message(thread, words, id);
        if let Json::Object(members) = &mut say {
            members.iter_mut().filter(|(name, _)| stops && name == "deliveryIntent").for_each(|(_, how)| *how = Json::string("restart"));
        }
        say
    };
    dispatch(api, thread, words, &mark_or_new(mark), say).map(drop)
}

/// What `/btw` in T3 Code does: a side chat that knows all that the thread knows, while that one goes on with its work.
pub fn ask(t3_home: &Path, thread: &str, words: &str, mark: &str) -> Result<(), String> {
    ask_to(&T3Api::connect(t3_home)?.ok_or(NOT_OPEN)?, thread, words, mark)
}

pub fn ask_to(api: &T3Api, thread: &str, words: &str, mark: &str) -> Result<(), String> {
    let (mark, side_of) = (mark_or_new(mark), |id: &str| format!("{}{id}", Aside::THREAD));
    // First only the side chat. If its message has to be sent again, that one is used again, and no empty one is left behind.
    let id = dispatch(api, thread, words, &mark, |id| fork(thread, &side_of(id), &format!("{id}-fork"), "By the way"))?;
    let (side, prompt) = (side_of(&id), Aside::prompt(words));
    dispatch(api, &side, words, &mark, |id| message(&side, &prompt, id)).map(drop)
}

/// Says yes to a plan, as "Implement" in T3 Code does: Claude leaves the plan mode, and hears its plan. What it may do without asking stays as it is.
pub fn build(api: &T3Api, thread: &str, plan: &str, text: &str) -> Result<(), String> {
    let words = format!("PLEASE IMPLEMENT THIS PLAN:\n{}", text.trim());
    let mode = |id: &str| {
        let members = [("type", "thread.interaction-mode.set"), ("threadId", thread), ("interactionMode", "default"), ("commandId", &format!("{id}-mode"))];
        Json::Object(members.into_iter().map(|(name, value)| (name.into(), Json::string(value))).collect())
    };
    dispatch(api, thread, "", plan, mode)?;
    let say = |id: &str| {
        let mut say = message(thread, &words, id);
        if let Json::Object(members) = &mut say {
            members.push(("sourcePlanRef".into(), Json::Object(vec![("threadId".into(), Json::string(thread)), ("planId".into(), Json::string(plan))])));
        }
        say
    };
    dispatch(api, thread, &words, plan, say).map(drop)
}

/// Answers what Claude waits for. `answer`: "decision" or "answers", and what it is. The same answer counts only once, however often it is sent.
pub fn respond(api: &T3Api, thread: &str, request: &str, (name, answer): &(&'static str, Json<'static>)) -> Result<(), String> {
    dispatch(api, thread, &answer.compact(), request, |id| {
        let members = [("type", "runtime-request.respond"), ("threadId", thread), ("requestId", request), ("commandId", &format!("{id}-answer"))];
        let mut members: Vec<(Cow<str>, Json)> = members.into_iter().map(|(name, value)| (name.into(), Json::string(value))).collect();
        members.push(((*name).into(), answer.clone()));
        Json::Object(members)
    })
    .map(drop)
}

/// Stops what Claude does now. Messages that wait there go on waiting.
pub fn stop(api: &T3Api, thread: &str, run: &str) -> Result<(), String> {
    let members = [("type", "run.interrupt"), ("threadId", thread), ("runId", run), ("commandId", &new_id())];
    let mut members: Vec<(Cow<str>, Json)> = members.into_iter().map(|(name, value)| (name.into(), Json::string(value))).collect();
    members.push(("holdQueue".into(), Json::Bool(true)));
    api.call("orchestration.dispatchCommand", Json::Object(members)).map(drop)
}

/// "Auto" in T3 Code: Claude itself decides about routine steps. T3 Code refuses it while a turn runs.
pub fn set_auto(api: &T3Api, thread: &str) -> Result<(), String> {
    let members = [("type", "thread.runtime-mode.set"), ("threadId", thread), ("runtimeMode", "auto"), ("commandId", &new_id())];
    api.call("orchestration.dispatchCommand", Json::Object(members.map(|(name, value)| (Cow::from(name), Json::string(value))).into())).map(drop)
}

fn mark_or_new(mark: &str) -> String {
    if mark.is_empty() { new_id() } else { mark.to_owned() }
}

/// Returns the id with which T3 Code took it.
fn dispatch<'a>(api: &T3Api, thread: &str, words: &str, mark: &str, command: impl Fn(&str) -> Json<'a>) -> Result<String, String> {
    let mut result = Ok(String::new());
    // T3 Code does the same command only once, and then answers as it did the first time. It also remembers what it refused, for example while
    // the chat was in the archive. That one has never arrived, so the next one is tried, and always in the same order.
    for attempt in 0..10 {
        let id = format!("classroom-{}", fingerprint::of(&format!("{attempt}\n{mark}\n{thread}\n{words}"), 16).to_lowercase());
        result = api.call("orchestration.dispatchCommand", command(&id)).map(|_| id);
        if !result.as_ref().is_err_and(|why| why.contains(REJECTED)) {
            break;
        }
    }
    result
}

/// A new chat with a question about the program. That Claude may do nothing without being allowed, and nobody allows it anything.
pub fn start_question(api: &T3Api, thread: &str, project: &str, instance: &str, (text, model): (&str, &str)) -> Result<(), String> {
    let members = [("type", "thread.create"), ("threadId", thread), ("projectId", project), ("title", "Question about the classroom"), ("runtimeMode", "approval-required"),
        ("interactionMode", "default"), ("createdBy", "user"), ("creationSource", "web")];
    let mut members: Vec<(Cow<str>, Json)> = members.into_iter().map(|(name, value)| (name.into(), Json::string(value))).collect();
    members.push(("commandId".into(), Json::string(&format!("{thread}-create"))));
    members.extend(["branch", "worktreePath"].map(|name| (name.into(), Json::Null)));
    members.push(("modelSelection".into(), Json::Object(vec![("instanceId".into(), Json::string(instance)), ("model".into(), Json::string(model))])));
    api.call("orchestration.dispatchCommand", Json::Object(members))?;
    api.call("orchestration.dispatchCommand", message(thread, text, thread)).map(drop)
}

/// A side chat of this thread that answers one question. What it may do without asking is nothing, whatever the thread itself may.
pub fn ask_aside(api: &T3Api, thread: &str, side: &str, text: &str) -> Result<(), String> {
    let send = |command: Json| api.call("orchestration.dispatchCommand", command).map(drop);
    send(fork(thread, side, &format!("{side}-fork"), "Question from the classroom"))?;
    let mode = [("type", "thread.runtime-mode.set"), ("threadId", side), ("runtimeMode", "approval-required"), ("commandId", &format!("{side}-mode"))];
    send(Json::Object(mode.map(|(name, value)| (Cow::from(name), Json::string(value))).into()))?;
    send(message(side, text, side))
}

/// The start of a side chat. It knows all that the thread knows.
fn fork(thread: &str, side: &str, command: &str, title: &str) -> Json<'static> {
    let members = [("type", "thread.fork"), ("sourceThreadId", thread), ("targetThreadId", side), ("commandId", command), ("title", title),
        ("createdBy", "user"), ("creationSource", "web")];
    let mut members: Vec<(Cow<str>, Json)> = members.into_iter().map(|(name, value)| (name.into(), Json::string(value))).collect();
    members.push(("sourcePoint".into(), Json::Object(vec![("type".into(), Json::string("latest_stable"))])));
    members.push(("sideChat".into(), Json::Bool(true)));
    Json::Object(members)
}

pub fn delete_question(api: &T3Api, thread: &str) -> Result<(), String> {
    let members = [("type", "thread.delete"), ("threadId", thread), ("commandId", &new_id())].map(|(name, value)| (Cow::from(name), Json::string(value)));
    api.call("orchestration.dispatchCommand", Json::Object(members.into())).map(drop)
}

/// What "Settle" in T3 Code does. It refuses while the thread works or waits for an answer.
pub fn settle(t3_home: &Path, thread: &str) -> Result<(), String> {
    settle_to(&T3Api::connect(t3_home)?.ok_or(NOT_OPEN)?, thread)
}

pub fn settle_to(api: &T3Api, thread: &str) -> Result<(), String> {
    let members = [("type", "thread.settle"), ("threadId", thread), ("commandId", &new_id())].map(|(name, value)| (Cow::from(name), Json::string(value)));
    api.call("orchestration.dispatchCommand", Json::Object(members.into())).map(drop)
}

/// The way back, as "Un-settle" there does it. Nothing goes to Claude.
pub fn unsettle(t3_home: &Path, thread: &str) -> Result<(), String> {
    unsettle_to(&T3Api::connect(t3_home)?.ok_or(NOT_OPEN)?, thread)
}

pub fn unsettle_to(api: &T3Api, thread: &str) -> Result<(), String> {
    let members = [("type", "thread.unsettle"), ("threadId", thread), ("reason", "user"), ("commandId", &new_id())].map(|(name, value)| (Cow::from(name), Json::string(value)));
    api.call("orchestration.dispatchCommand", Json::Object(members.into())).map(drop)
}

fn message<'a>(thread: &'a str, words: &'a str, id: &str) -> Json<'a> {
    let mode = Json::Object(vec![("type".into(), Json::string("start_immediately"))]);
    let members = [("type", "message.dispatch"), ("threadId", thread), ("text", words), ("deliveryIntent", "auto"), ("createdBy", "user"), ("creationSource", "web")];
    let mut members: Vec<(Cow<str>, Json)> = members.into_iter().map(|(name, value)| (name.into(), Json::string(value))).collect();
    members.extend(["commandId", "messageId"].map(|name| (name.into(), Json::string(&format!("{id}-say")))));
    members.extend([("attachments".into(), Json::List(Vec::new())), ("dispatchMode".into(), mode)]);
    Json::Object(members)
}

/// Finds and closes the page's tabs beside other threads, whose chats they can hide. It keeps its key: a click must not wait for a new one twice.
#[derive(Default)]
pub struct Tabs(Key);

impl Tabs {
    pub fn covers(&mut self, url: &str, thread: &str) -> Result<Vec<String>, String> {
        self.covers_at(&here()?, url, thread)
    }

    fn covers_at(&mut self, place: &Place, url: &str, thread: &str) -> Result<Vec<String>, String> {
        if is_home(&place.state_dir, thread) {
            return Ok(Vec::new());
        }
        let list = |api: &T3Api| call(api, "preview.list", Json::Object(vec![("threadId".into(), Json::string(thread))]));
        let tabs = self.0.with(&place.t3_home, list)?.unwrap_or_default();
        Ok(tabs_where(&tabs, |port, _| Some(port) == port_of(url)).1)
    }

    /// T3 Code then closes the panel, if nothing else is in it.
    pub fn uncover(&mut self, thread: &str, tabs: &[String]) -> Result<(), String> {
        self.uncover_at(&here()?, thread, tabs)
    }

    fn uncover_at(&mut self, place: &Place, thread: &str, tabs: &[String]) -> Result<(), String> {
        if tabs.is_empty() {
            return Ok(());
        }
        // One that is closed already is fine for T3 Code.
        let which = |tab: &str| Json::Object(vec![("threadId".into(), Json::string(thread)), ("tabId".into(), Json::string(tab))]);
        self.0.with(&place.t3_home, |api| tabs.iter().try_for_each(|tab| call(api, "preview.close", which(tab)).map(drop))).map(drop)
    }
}

/// A key of T3 Code, and since when. Getting one starts a program of T3 Code, which takes a second or more, so it is used again.
#[derive(Default)]
pub struct Key(Option<(T3Api, Instant)>);

impl Key {
    /// None if T3 Code does not answer.
    pub fn with<T>(&mut self, t3_home: &Path, work: impl Fn(&T3Api) -> Result<T, String>) -> Result<Option<T>, String> {
        // It can also have run out while the computer slept, or T3 Code has started again. Then it is done again with a new one.
        if let Some(Ok(done)) = self.0.as_ref().filter(|(_, since)| since.elapsed() < KEEP_KEY).map(|(api, _)| work(api)) {
            return Ok(Some(done));
        }
        self.0 = None;
        self.0 = T3Api::connect(t3_home)?.map(|api| (api, Instant::now()));
        self.0.as_ref().map(|(api, _)| work(api)).transpose()
    }
}

/// Forgets the thread, and removes what it needed. For when T3 Code is gone, or cannot be asked.
pub fn forget(state_dir: &Path) {
    let place = Place { t3_home: PathBuf::new(), state_dir: state_dir.into() };
    if let Some(room) = place.room() {
        place.remove_folder(&room);
    }
    let _ = std::fs::remove_file(place.room_file());
}

fn state_dir() -> PathBuf {
    local_files::home().join(".claude-classroom")
}

fn here() -> Result<Place, String> {
    let t3_home = t3_api::home().ok_or("T3 Code was not found on this computer. Install it and open it once.")?;
    Ok(Place { t3_home, state_dir: state_dir() })
}

/// The server of T3 Code on this computer, without a key, and its version. None if nobody answers, or somebody else.
fn about(t3_home: &Path) -> Option<(T3Api, String)> {
    let runtime = std::fs::read(t3_home.join("userdata").join("server-runtime.json")).ok()?;
    let port = serde_json::from_slice::<serde_json::Value>(&runtime).ok()?["port"].as_u64().and_then(|port| u16::try_from(port).ok()).filter(|port| *port != 0)?;
    let api = T3Api::at((Ipv4Addr::LOCALHOST, port).into(), "");
    let (200, text) = api.first(ABOUT).ok()? else { return None };
    let about = Json::parse(&text).ok()?;
    let ours = std::fs::read_to_string(t3_home.join("userdata").join("environment-id")).unwrap_or_default();
    let is_ours = !ours.trim().is_empty() && about.text("environmentId").as_deref() == Some(ours.trim());
    let version = about.text("serverVersion").map(|version| classroom_core::text::clean(&version, 40)).unwrap_or_default();
    is_ours.then_some((api, version))
}

const ABOUT: &str = "/.well-known/t3/environment";

/// Custom CSS in themes came between 0.1.9 and 0.1.12. True if it is not clear.
fn has_css(version: &str) -> bool {
    let mut numbers = version.split(['.', '-', '+']).map(|part| part.parse::<u32>().ok());
    let version = (numbers.next().flatten(), numbers.next().flatten(), numbers.next().flatten());
    let (Some(major), Some(minor), Some(patch)) = version else { return true };
    (major, minor, patch) > (0, 1, 9)
}

/// As it stands here, because `Server` has the commands for both protocols.
fn call(api: &T3Api, method: &str, payload: Json) -> Result<String, String> {
    api.ask(method, payload)
}

/// A server of T3 Code, and how it wants to be spoken to. Before version 0.1 (protocol 1) it had the same commands, but some of them at other places.
struct Server<'a> {
    t3_home: &'a Path,
    api: &'a T3Api,
    is_old: bool,
}

/// For the helper: call `tend` every second or two, on a thread that may wait. It costs next to nothing until T3 Code starts.
#[derive(Default)]
pub struct Keeper {
    seen: Option<SystemTime>,
    failures: u32,
    /// So often in a row T3 Code did not do what it was asked.
    strikes: u32,
    /// The name that was settled last, since T3 Code has started, and when: our thread has it, or one of the person.
    named: Option<(String, Instant)>,
    leave_until: Option<Instant>,
    /// Each name moves this on by `NAME_EVERY`.
    names_until: Option<Instant>,
    /// The database of T3 Code when our thread was last seen in its place, and when that was.
    in_place: Option<(t3_threads::Marks, Instant)>,
    /// How often in a row it was put back there, and when it was last.
    put_back: Option<(u32, Instant)>,
    key: Key,
    /// The tab has to be checked: somebody has looked at the page since the last time, or it could not be opened yet.
    was_open: bool,
    /// The app whose start was seen last.
    app: Option<ProcessId>,
    /// It has just been started, and nobody has asked for that yet.
    has_started: bool,
    /// The problems that were told already.
    told: Vec<String>,
    /// The last problem since our thread was there.
    problem: Option<String>,
    /// Why our thread is not in T3 Code, and since when that is known.
    missing: Option<(String, Instant)>,
    /// When it was last checked whether something is missing.
    checked: Option<Instant>,
}

/// More different ones are not told.
const MOST_TOLD: usize = 20;

/// T3 Code's key is good for five minutes.
const KEEP_KEY: Duration = Duration::from_secs(240);
/// Twice as long after each further failure, up to 160 seconds: whoever has repaired something looks at the list and waits.
const LEAVE_ALONE: Duration = Duration::from_secs(20);
/// A slow computer needs this long, so nobody is told before.
const MAY_TAKE: Duration = Duration::from_secs(90);
/// T3 Code writes every name into its history. So a few may follow each other at once, and after that only one in this time.
const NAME_EVERY: Duration = Duration::from_secs(10);
const NAMES_AT_ONCE: u32 = 4;
/// While there is news: the person can have taken it away by hand.
const LOOK_AT_NAME: Duration = Duration::from_secs(600);

/// So often our thread is put back into its place at once. After that something may work against us, so the pauses grow, from 20 seconds to
/// 40 minutes. It is at once again after 10 minutes in which nobody has touched it. A person who pins or sorts a dozen chats is not against us:
/// each of these can land above our thread.
const AT_ONCE: u32 = 30;
const PEACE: Duration = Duration::from_secs(600);
/// The date of a file can miss a change.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// So often it is tried again quickly after T3 Code has started: when something fails, and when there is no answer yet, which costs less.
/// A computer that has just started can be slower than that, so afterwards `keep_tab` goes on, less often.
const MAX_FAILURES: u32 = 5;
const MAX_SILENCE: u32 = 15;
/// Later the person is busy with something there, and this helper has only started late.
const HAS_JUST_STARTED: Duration = Duration::from_secs(60);

impl Keeper {
    /// All of its work, in this order, and whether T3 Code runs. Asked every second, so it finds its place only once.
    pub fn tend(&mut self, url: &str, viewers: impl Fn() -> usize, title: impl Fn() -> String) -> (Result<(), String>, bool) {
        let Ok(place) = here() else { return (Ok(()), false) };
        let in_place = self.tend_at(&place, url).and(self.guard(&place, url));
        let all = in_place.and(self.keep_tab(&place, url, viewers())).and(self.name_at(&place, &title()));
        let all = self.look_for_it(&place, all);
        (self.tell_once(&place, all), t3_api::last_start(&place.t3_home).is_some())
    }

    /// Why our thread has not been in T3 Code's list for a while. None: it is there, or T3 Code is only closed.
    pub fn missing(&self) -> Option<&str> {
        self.missing.as_ref().filter(|(_, since)| since.elapsed() >= MAY_TAKE).map(|(why, _)| &**why)
    }

    /// Notices when our thread is not there, also when nothing has failed because there is nobody to ask.
    fn look_for_it(&mut self, place: &Place, result: Result<(), String>) -> Result<(), String> {
        self.problem = result.as_ref().err().cloned().or(self.problem.take());
        if self.checked.is_some_and(|at| at.elapsed() < LOOK_AGAIN) {
            return result;
        }
        self.checked = Some(Instant::now());
        let is_made = place.room().is_some_and(|room| room.is_made);
        let runs = t3_api::last_start(&place.t3_home).is_some();
        if is_made && runs && self.strikes == 0 {
            (self.problem, self.missing) = (None, None);
            return result;
        }
        let why = place.why_silent().or_else(|| self.problem.clone().filter(|_| runs && !is_made));
        self.missing = why.clone().map(|why| (why, self.missing.take().map_or_else(Instant::now, |(_, since)| since)));
        result.and(why.map_or(Ok(()), Err))
    }

    /// Each problem comes once, with the version of T3 Code, also if others come in between.
    fn tell_once(&mut self, place: &Place, result: Result<(), String>) -> Result<(), String> {
        let Err(why) = result else { return Ok(()) };
        if self.told.contains(&why) || self.told.len() >= MOST_TOLD {
            return Ok(());
        }
        self.told.push(why.clone());
        Err(place.with_version(&why))
    }

    /// Whether T3 Code has just been started, and has our thread. Says so once.
    pub fn has_started(&mut self) -> bool {
        std::mem::take(&mut self.has_started)
    }

    /// Gives our thread this name, once T3 Code has it.
    pub fn name(&mut self, title: &str) -> Result<(), String> {
        let Ok(place) = here() else { return Ok(()) };
        let result = self.name_at(&place, title);
        self.tell_once(&place, result)
    }

    /// Whoever closes the tab with its little X would have an empty panel until T3 Code starts again. So when nobody looks any more,
    /// this makes sure that the tab is there.
    fn keep_tab(&mut self, place: &Place, url: &str, viewers: usize) -> Result<(), String> {
        self.was_open |= viewers > 0;
        if viewers > 0 || !self.was_open {
            return Ok(());
        }
        self.keep_tab_at(place, url)
    }

    fn keep_tab_at(&mut self, place: &Place, url: &str) -> Result<(), String> {
        if !self.may_ask(place) {
            return Ok(());
        }
        let Some(_turn) = place.take_turn() else { return Ok(()) };
        self.was_open = !self.restore(place, url)?;
        Ok(())
    }

    /// Whether it worked. Only with a turn.
    fn restore(&mut self, place: &Place, url: &str) -> Result<bool, String> {
        let id = || place.room().map(|room| room.id);
        let before = id();
        let result = self.key.with(&place.t3_home, |api| place.show_with(api, url)).map(|shown| shown.is_some());
        self.done(&result);
        if id() != before {
            self.named = None; // A new thread has no name of ours yet.
        }
        result
    }

    /// Puts our thread back if it was settled, archived, snoozed, unpinned or deleted, or if another one is above it. Looks into T3 Code's database, and
    /// only after that has changed.
    fn guard(&mut self, place: &Place, url: &str) -> Result<(), String> {
        self.guard_at(place, url, |id| {
            let is_gone = || t3_threads::is_gone(&place.t3_home, id).then(|| (r#"{"deletedAt":"before"}"#.into(), Vec::new()));
            t3_threads::look_closely(&place.t3_home, id).or_else(is_gone)
        })
    }

    fn guard_at(&mut self, place: &Place, url: &str, look: impl Fn(&str) -> Option<(String, Vec<String>)>) -> Result<(), String> {
        if !self.may_ask(place) || self.put_back.is_some_and(|(times, at)| at.elapsed() < pause_after(times)) {
            return Ok(());
        }
        let marks = t3_threads::changes(&place.t3_home);
        if self.in_place.as_ref().is_some_and(|(seen, at)| *seen == marks && at.elapsed() < LOOK_AGAIN) {
            return Ok(());
        }
        let Some(room) = place.room() else { return Ok(()) };
        // What cannot be read is left alone. One that is not made yet, because T3 Code has refused or was closed halfway, is not in its place.
        let is_there = || look(&room.id).is_none_or(|(thread, others)| Json::parse(&thread).map_or(true, |t| {
            place.keep_name(&room, &t);
            Standing::of(&t).is_in_place(&others)
        }));
        if room.is_made && is_there() {
            self.in_place = Some((marks, Instant::now()));
            return Ok(());
        }
        let Some(_turn) = place.take_turn() else { return Ok(()) };
        let times = self.put_back.filter(|(times, at)| at.elapsed() < PEACE.max(pause_after(*times) * 2)).map_or(0, |(times, _)| times);
        self.put_back = Some((times + 1, Instant::now()));
        self.restore(place, url).map(drop)
    }

    /// T3 Code runs, has our thread, and did not fail just now.
    fn may_ask(&self, place: &Place) -> bool {
        let start = t3_api::last_start(&place.t3_home);
        start.is_some() && start == self.seen && self.leave_until.is_none_or(|until| Instant::now() >= until)
    }

    /// Whether it worked. If not, T3 Code was closed, or something is wrong. Getting a key costs time, so do not hurry.
    fn done(&mut self, result: &Result<bool, String>) -> bool {
        let done = matches!(result, Ok(true));
        self.leave_until = None;
        if done {
            self.strikes = 0;
        } else {
            (self.key, self.leave_until) = (Key::default(), Some(Instant::now() + LEAVE_ALONE * (1 << self.strikes.min(3))));
            self.strikes += 1;
        }
        done
    }

    fn name_at(&mut self, place: &Place, title: &str) -> Result<(), String> {
        let now = Instant::now();
        if !self.may_ask(place) {
            return Ok(());
        }
        if self.named.as_ref().is_some_and(|(named, at)| named == title && (title == TITLE || at.elapsed() < LOOK_AT_NAME)) {
            return Ok(());
        }
        let names_until = self.names_until.filter(|until| *until > now).unwrap_or(now);
        if names_until > now + NAME_EVERY * (NAMES_AT_ONCE - 1) {
            return Ok(()); // The next look has the newest name.
        }
        self.names_until = Some(names_until + NAME_EVERY);
        let result = self.rename(place, title);
        if self.done(&result) {
            self.named = Some((title.to_owned(), Instant::now()));
        }
        result.map(drop)
    }

    /// False if T3 Code does not answer. A name of the person stays, but they can change it back, so the next news looks again.
    fn rename(&mut self, place: &Place, title: &str) -> Result<bool, String> {
        let Some(room) = place.room().filter(|room| room.is_made) else { return Ok(true) };
        let done = self.key.with(&place.t3_home, |api| {
            let api = Server::of(&place.t3_home, api);
            let (status, thread) = api.read(&room.id)?;
            if !matches!(status, 200 | 404) {
                return Err(format!("T3 Code could not show the thread ({status})."));
            }
            if title_in(&thread).is_some_and(|now| now != title && is_our_title(&now)) {
                api.command(&room, RENAME, vec![("title", Json::string(title))])?;
            }
            Ok(())
        });
        done.map(|done| done.is_some())
    }

    /// Only for a new window, and not when the server behind it was started again: the person reads something there.
    fn is_new(&self, app: Option<ProcessId>, start: Option<SystemTime>) -> bool {
        let is_fresh = || start.and_then(|at| at.elapsed().ok()).is_some_and(|age| age < HAS_JUST_STARTED);
        app.is_some() && app != self.app && is_fresh()
    }

    fn tend_at(&mut self, place: &Place, url: &str) -> Result<(), String> {
        let start = t3_api::last_start(&place.t3_home);
        if start == self.seen || start.is_none() {
            return Ok(());
        }
        let Some(_turn) = place.take_turn() else { return Ok(()) };
        if self.failures == 0 {
            place.begin_again()?;
        }
        self.key = Key::default(); // The port and the key of the start before.
        let mut result = place.show(url);
        // A server that has just started may need a moment.
        let patience = match result {
            Ok(Shown::InList | Shown::Gone) => 0,
            Ok(Shown::Later) => MAX_SILENCE,
            Err(_) => MAX_FAILURES,
        };
        self.failures += 1;
        if self.failures >= patience {
            if result == Ok(Shown::Later) {
                result = place.why_silent().map_or(Ok(Shown::Later), Err);
            }
            // What is known about the name, and the key, are from before this start.
            let was_open = !matches!(result, Ok(Shown::InList | Shown::Gone));
            let app = t3_api::app(&place.t3_home);
            let has_started = matches!(result, Ok(Shown::InList)) && self.is_new(app, start);
            let app = app.or(self.app);
            *self = Keeper { seen: start, names_until: self.names_until, put_back: self.put_back, was_open, app, has_started, told: std::mem::take(&mut self.told),
                problem: self.problem.take(), missing: self.missing.take(), checked: self.checked, ..Keeper::default() };
        }
        result.map(drop)
    }
}

/// While this is there, nobody else changes anything of ours in T3 Code.
struct Alone(Option<File>);

impl Drop for Alone {
    fn drop(&mut self) {
        // Not only closed: a program that another thread starts right now has a copy of it for a moment.
        let _ = self.0.as_ref().map(File::unlock);
    }
}

impl Place {
    /// An installation or a removal has this all the time, and the helper while it changes something of ours in T3 Code. Otherwise there could
    /// be two threads, or a new one after a removal. None if somebody else has it.
    fn take_turn(&self) -> Option<Alone> {
        // Where nothing can be locked, it goes on without.
        lock_file(&self.state_dir.join("install.lock")).map_or(Some(Alone(None)), |lock| lock.map(|lock| Alone(Some(lock))))
    }

    fn place(&self, url: &str) -> Result<String, String> {
        check(url)?;
        self.want()?;
        // The thread does not need the action, and appears without it, too.
        let action = self.change_settings(|settings| put_action(settings, url));
        let meanwhile = if action.is_ok() { MEANWHILE } else { MEANWHILE_NOWHERE };
        self.publish_theme();
        // The icon of an earlier version. A new thread gets its own later.
        if let Some(folder) = self.room().map(|room| self.folder(&room)).filter(|f| f.is_dir()) {
            let _ = write_file(&folder.join("favicon.svg"), ICON, false);
        }
        let first = if self.has_look() == Ok(true) {
            "The first time, click \"Open the classroom\" there."
        } else if !self.can_have_look() {
            "The first time, open the right panel there and maximize it."
        } else {
            "The first time, open the right panel there and maximize it.\nOr run this, and it fills the window by itself. It replaces the theme that \
             T3 Code has now: claude-reporter plugin look on"
        };
        let next = match self.show(url) {
            Ok(Shown::InList) => format!("Click \"Classroom\" at the top of the list in T3 Code. {first}"),
            Ok(Shown::Later) => match self.why_silent() {
                Some(why) if [LOCAL_OFF, ONLY_WSL].contains(&&*why) => return Err(format!("{why} {MEANWHILE_NOWHERE}")),
                Some(why) => return Err(format!("{why} {meanwhile}")),
                None => format!("Open T3 Code's desktop app and click \"Classroom\" at the top of the list. {first}"),
            },
            Ok(Shown::Gone) => return Err(format!("{NOT_KEPT} {meanwhile}")),
            Err(why) if why == NO_PANEL => return Err(why),
            Err(why) => return Err(format!("{why} {meanwhile}")),
        };
        Ok(match action {
            Ok(()) => next,
            Err(why) => format!("{next}\nOnly the button in the details of the other threads is missing: {why}"),
        })
    }

    /// Once for each start of T3 Code: what was lost is wanted as long as the plugin is installed, and what T3 Code did not want before gets one more
    /// chance, because it can be another version now.
    fn begin_again(&self) -> Result<(), String> {
        match self.room() {
            None if plugin::is_installed(&self.state_dir) => self.lost_room().map_or_else(|| self.want(), |room| self.remember(&room)),
            Some(room) if room.lost >= MOST_LOST => self.remember(&Room { lost: MOST_LOST - 1, ..room }),
            _ => Ok(()),
        }
    }

    /// From now on, our thread is to be there.
    fn want(&self) -> Result<(), String> {
        // Also if it is there: the file can be damaged.
        self.remember(&self.room().map_or_else(|| Room { id: new_id(), ..Room::default() }, |room| Room { lost: 0, ..room }))
    }

    /// Why nobody gives us a key although T3 Code is there. None: it is not open, or has not finished its start, and that is no problem.
    fn why_silent(&self) -> Option<String> {
        // What is left of a server that did not end properly says nothing. So first see whether somebody answers.
        let Some((api, _)) = t3_api::last_start(&self.t3_home).and_then(|_| about(&self.t3_home)) else { return self.why_nobody() };
        let (status, session) = api.http("GET", "/api/auth/session", "").ok()?;
        let session = Json::parse(&session).unwrap_or(Json::Null);
        let ways = session.get("auth").and_then(|auth| auth.list("bootstrapMethods")).unwrap_or_default();
        match status {
            200 if ways.contains(&Json::string("desktop-bootstrap")) => None,
            200 => Some("Only the server of T3 Code runs, and not its desktop app. The entry can only be in the app.".into()),
            _ => Some(format!("T3 Code did not say how it can be asked ({status}).")),
        }
    }

    /// The same if there is no server of the app.
    fn why_nobody(&self) -> Option<String> {
        let settings = std::fs::read(self.t3_home.join("userdata").join("desktop-settings.json")).unwrap_or_default();
        let settings = serde_json::from_slice::<serde_json::Value>(&settings).unwrap_or_default();
        if settings["localEnvironmentEnabled"] == false {
            return Some(LOCAL_OFF.into());
        }
        if t3_api::uses_wsl(&self.t3_home) && settings["wslOnly"] == true {
            return Some(ONLY_WSL.into());
        }
        t3_api::is_alive(&self.t3_home).then(|| UNREACHABLE.into())
    }

    fn whereabouts(&self, helper_runs: bool) -> String {
        // The database says it also while T3 Code is closed.
        let room = self.room();
        let thread = room.as_ref().and_then(|room| t3_threads::look_closely(&self.t3_home, &room.id)).and_then(|(thread, _)| Json::parse(&thread).ok().map(|t| Standing::of(&t)));
        let is_away = match thread {
            Some(now) if !now.is_deleted && !now.is_archived && !now.is_resting => return "\"Classroom\" is in the list of T3 Code.".into(),
            Some(now) => !now.is_deleted,
            None => false,
        };
        let what = if is_away { "\"Classroom\" was put away in T3 Code" } else { "\"Classroom\" is not in T3 Code yet" };
        if room.is_none() {
            return format!("{what}. Run the setup again.");
        }
        let is_open = about(&self.t3_home).is_some();
        // To ask for a key shows whether T3 Code refuses us.
        let why = self.why_silent().or_else(|| T3Api::connect(&self.t3_home).err().filter(|_| is_open));
        match why {
            Some(why) => self.with_version(&format!("{what}. {why}")),
            None if !helper_runs => format!("{what}, and the classroom does not run, so nobody puts it there. Run the setup again while T3 Code is open."),
            None if !is_open => format!("{what}, because T3 Code is closed. Open it, and it appears there within a minute."),
            None => {
                let log = crate::failures::path(&self.state_dir);
                self.with_version(&format!("{what}. T3 Code is open, so it should appear within a minute. If not, the end of {} says why.", log.display()))
            }
        }
    }

    /// For whoever has to find out what is wrong.
    fn with_version(&self, why: &str) -> String {
        let version = about(&self.t3_home).map(|(_, version)| version).filter(|version| !version.is_empty());
        format!("{why} (T3 Code {})", version.as_deref().unwrap_or("does not answer, so its version is not known"))
    }

    /// False only if this T3 Code runs, and has no themes with CSS.
    fn can_have_look(&self) -> bool {
        about(&self.t3_home).is_none_or(|(_, version)| has_css(&version))
    }

    fn unplace(&self) -> Result<String, String> {
        self.change_settings(|settings| {
            let changed = remove_action(settings);
            forget_look(settings) || changed
        })?;
        let _ = std::fs::remove_file(self.theme_file()); // Whoever has chosen it gets T3 Code's own look.
        const BY_HAND: &str = "The button is gone, but T3 Code still has the project \"Claude Classroom\". Open T3 Code and do this again, or delete it there.";
        let Some(room) = self.room() else { return Ok("Claude Classroom is no longer in T3 Code.".into()) };
        if room.is_begun {
            let Ok(Some(api)) = T3Api::connect(&self.t3_home) else { return Err(BY_HAND.into()) };
            let api = Server::of(&self.t3_home, &api);
            let thread = api.thread(&room.id)?;
            if !matches!(thread.0, 200 | 404) {
                return Err(BY_HAND.into());
            }
            let is_there = thread.0 == 200 && title_in(&thread.1).is_some();
            // What stays is the person's from now on, with the folder that it works in.
            if is_there && has_messages(&thread.1) {
                if title_in(&thread.1).is_some_and(|now| now != TITLE && is_our_title(&now)) {
                    api.command(&room, RENAME, vec![("title", Json::string(TITLE))])?;
                }
                let _ = std::fs::remove_file(self.room_file());
                return Ok("The button is gone. You wrote in the thread \"Classroom\", so it stays. Delete it in T3 Code if you like.".into());
            }
            if is_there {
                let only_unused = ("onlyIfUnused", Json::Bool(true));
                api.command(&room, "thread.delete", vec![only_unused]).map_err(|why| format!("{BY_HAND} {why}"))?;
            }
            let (status, projects) = api.projects()?;
            if status != 200 {
                return Err(BY_HAND.into());
            }
            // The person may have deleted it already. T3 Code refuses if they have started other threads in it: those are theirs.
            if has_project(&projects, &room.id) && !api.project(&room, "project.delete", Vec::new())? {
                let _ = std::fs::remove_file(self.room_file());
                return Ok("The button is gone. The project \"Claude Classroom\" still holds threads of yours, so it stays. Delete it in T3 Code if you like.".into());
            }
        }
        let _ = std::fs::remove_file(self.room_file());
        self.remove_folder(&room);
        Ok("Claude Classroom is no longer in T3 Code.".into())
    }

    fn remove_folder(&self, room: &Room) {
        let folder = self.folder(room);
        let _ = std::fs::remove_file(folder.join("favicon.svg"));
        // Only if they are empty.
        let _ = std::fs::remove_dir(&folder);
        let _ = std::fs::remove_dir(self.state_dir.join("t3"));
    }

    /// Makes the thread if that was not done yet, and puts it and its tab back into their places.
    fn show(&self, url: &str) -> Result<Shown, String> {
        check(url)?;
        if self.room().is_none() {
            return Ok(Shown::Gone);
        }
        T3Api::connect(&self.t3_home)?.map_or(Ok(Shown::Later), |api| self.show_with(&api, url))
    }

    fn show_with(&self, api: &T3Api, url: &str) -> Result<Shown, String> {
        let Some(mut room) = self.room() else { return Ok(Shown::Gone) };
        let api = &Server::of(&self.t3_home, api);
        let mut standing = if room.is_made { self.standing(api, &room)? } else { None };
        if room.is_made && standing.is_none() {
            room = self.renew(api, &room)?;
        }
        if !room.is_begun {
            if let Some(id) = self.left_behind(api)? {
                room = Room { id, is_begun: true, is_made: true, ..room };
                self.make_folder(&room)?;
                self.remember(&room)?;
                self.publish_theme();
                standing = self.standing(api, &room)?;
            }
        }
        if !room.is_made {
            // An empty chat would help nobody.
            let nothing = Json::Object(vec![("threadId".into(), Json::string(&room.id))]);
            if api.is_old && call(api.api, "preview.list", nothing).is_err_and(|why| why.ends_with(t3_api::NOT_KNOWN)) {
                return Err(NO_PANEL.into());
            }
            (room.is_begun, room.is_made) = (true, false);
            self.remember(&room)?;
            self.publish_theme(); // It holds the id.
            // T3 Code may have come only after the installation.
            let _ = self.change_settings(|settings| put_action(settings, url));
            if let Err(why) = self.make(api, &room) {
                return Err(self.start_over(api, &room, &why)?);
            }
            room.is_made = true;
            self.remember(&room)?;
            standing = self.standing(api, &room)?;
        }
        let standing = standing.ok_or(NOT_KEPT)?;
        if room.lost > 0 {
            room.lost = 0;
            self.remember(&room)?;
        }
        self.put_back(api, &room, &standing)?;
        let in_thread = || ("threadId".into(), Json::string(&room.id));
        let tabs = call(api.api, "preview.list", Json::Object(vec![in_thread()]))?;
        let (any, old) = tabs_in(&tabs, url);
        if !any {
            // Without a "runtime", the desktop app loads the page only when somebody looks at it.
            call(api.api, "preview.open", Json::Object(vec![in_thread(), ("url".into(), Json::string(url))]))?;
        }
        // Only now, because T3 Code closes the panel with its last tab.
        for tab in old {
            call(api.api, "preview.close", Json::Object(vec![in_thread(), ("tabId".into(), Json::string(&tab))]))?;
        }
        Ok(Shown::InList)
    }

    /// A thread of ours that nobody knows any more: its installation was removed while T3 Code was closed, or the person went back to an older T3 Code,
    /// which has another database, and is here again. With a new one, there would be two. One with messages is the person's.
    fn left_behind(&self, api: &Server) -> Result<Option<String>, String> {
        for (id, title) in t3_threads::beginning_with(&self.t3_home, OUR_ID) {
            if title == DELETED_TITLE || !is_our_title(&title) || !is_room_id(&id) {
                continue;
            }
            let (status, thread) = api.thread(&id)?;
            if status == 200 && title_in(&thread).is_some() && !has_messages(&thread) && has_project(&api.projects()?.1, &id) {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// The next thread gets the same name if this one is deleted. By then it is too late to look: T3 Code takes the name away with it.
    fn keep_name(&self, room: &Room, thread: &Json) {
        if Standing::of(thread).is_deleted {
            return;
        }
        let Some(title) = thread.text("title") else { return };
        let name = if is_our_title(&title) { "" } else { title.trim() };
        if name == room.name {
            return;
        }
        // Without a turn, it is for the next look.
        let Some(_turn) = self.take_turn() else { return };
        if let Some(mut now) = self.room().filter(|now| now.id == room.id) {
            now.name = name.to_owned();
            let _ = self.remember(&now);
        }
    }

    /// None if it was deleted. An address that T3 Code does not know (any more) is an error: or each start would make another thread.
    fn standing(&self, api: &Server, room: &Room) -> Result<Option<Standing>, String> {
        let (status, answer) = api.thread(&room.id)?;
        let json = Json::parse(&answer).unwrap_or(Json::Null);
        match (status, thread_in(&json)) {
            (200, Some(thread)) => Ok(Some(Standing::of(thread)).filter(|standing| !standing.is_deleted)),
            (404, _) if answer.contains("thread_not_found") => Ok(None),
            _ => Err(format!("T3 Code could not show the thread ({status}).")),
        }
    }

    /// Room for a new thread, because the person has deleted the old one. T3 Code takes no id twice, so this one gets its own project, too.
    fn renew(&self, api: &Server, old: &Room) -> Result<Room, String> {
        if old.lost >= MOST_LOST {
            return Err(NOT_KEPT.into());
        }
        // Refused if there are threads of the person in it. Then it stays, with its folder. It can also have been deleted together with the thread.
        if api.project(old, "project.delete", Vec::new())? || is_without(&api.projects()?, &old.id) {
            self.remove_folder(old);
        }
        let room = Room { id: new_id(), lost: old.lost + 1, name: old.name.clone(), ..Room::default() };
        self.remember(&room)?;
        Ok(room)
    }

    /// T3 Code never does again what it has once refused, and makes no project twice. So the next try needs another id, but only if that one has
    /// no thread. Returns what went wrong.
    fn start_over(&self, api: &Server, room: &Room, why: &str) -> Result<String, String> {
        if room.lost < MOST_LOST && (why.contains(REJECTED) || why.starts_with(NO_PROJECT)) && self.standing(api, room)?.is_none() {
            self.renew(api, room)?;
        }
        Ok(why.to_owned())
    }

    /// Nothing here starts Claude.
    fn put_back(&self, api: &Server, room: &Room, now: &Standing) -> Result<(), String> {
        let others = t3_threads::look_closely(&self.t3_home, &room.id).map(|(_, others)| others).unwrap_or_default();
        if now.is_archived {
            // Refused if somebody was faster, such as the person with "Undo". If it is still there, the next one says so.
            let _ = api.command(room, "thread.unarchive", Vec::new());
        }
        let order = |place: String| ("orderKey", Json::string(&place));
        if !now.is_pinned || now.is_resting {
            // This also ends "settled" and "snoozed".
            let pinned = api.command(room, "thread.pin", first_place(&others).map(order).into_iter().collect());
            if api.unless_unknown(pinned)?.is_none() && now.is_resting {
                // T3 Code had no pins before 0.0.36. Then it is at least in the list.
                api.unless_unknown(api.command(room, "thread.unsettle", vec![("reason", Json::string("user"))]))?;
            }
        }
        if let (true, false, Some(place)) = (now.is_pinned, now.is_first(&others), first_place(&others)) {
            // Refused if this T3 Code has no such order. The name and the tab matter more, and `guard` sees whether it worked.
            let _ = api.command(room, "thread.pin.reorder", vec![order(place)]);
        }
        Ok(())
    }

    /// Every command here has a fixed id, and T3 Code carries out each id only once. So this can stop anywhere and be done again.
    fn make(&self, api: &Server, room: &Room) -> Result<(), String> {
        let folder = self.make_folder(room)?;
        // Refused if it exists already. A thread without its project would be a mess, so look.
        let refusal = api.try_project(room, "project.create", vec![("title", Json::string("Claude Classroom")), ("workspaceRoot", Json::string(&folder.to_string_lossy()))])?;
        let projects = api.projects()?;
        if !has_project(&projects.1, &room.id) {
            return Err(if is_without(&projects, &room.id) {
                refusal.map_or_else(|| NO_PROJECT.into(), |why| format!("{NO_PROJECT} {why}"))
            } else {
                "T3 Code could not show its projects.".into()
            });
        }
        let model = Json::Object(vec![("instanceId".into(), Json::string("claudeAgent")), ("model".into(), Json::string("claude-opus-5-6"))]);
        let thread = vec![
            ("createdBy", Json::string("user")),
            ("creationSource", Json::string("server")),
            ("projectId", Json::string(&room.id)),
            ("title", Json::string(if room.name.is_empty() { TITLE } else { &room.name })),
            ("titleRenamed", Json::Bool(true)),
            // Nothing runs until the person writes there, and then Claude has to ask for everything.
            ("modelSelection", model),
            ("runtimeMode", Json::string("approval-required")),
            ("interactionMode", Json::string("default")),
            ("branch", Json::Null),
            ("worktreePath", Json::Null),
        ];
        api.command(room, "thread.create", thread)?;
        // Before 0.0.45, T3 Code can lack this. If it puts the thread away then, `guard` takes it back.
        api.unless_unknown(api.command(room, "thread.auto-settle.set", vec![("enabled", Json::Bool(false))]))?;
        // An archived project keeps its threads, but T3 Code no longer offers it for new ones. If that fails, it is only less tidy.
        api.project(room, "project.update", vec![("archived", Json::Bool(true))]).map(drop)
    }

    fn theme_file(&self) -> PathBuf {
        self.t3_home.join("userdata").join("themes").join(format!("{THEME}.json"))
    }

    /// Only for the looks, so nobody hears of a failure.
    fn publish_theme(&self) {
        let (Some(room), path) = (self.room(), self.theme_file()) else { return };
        let text = theme(&room.id);
        if std::fs::read_to_string(&path).is_ok_and(|now| now == text) {
            return;
        }
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = write_file(&path, &text, false);
    }

    fn has_look(&self) -> Result<bool, String> {
        if !self.can_have_look() {
            return Err("This version of T3 Code cannot change its look for the classroom. Click \"Classroom\" in its list, then open the right panel and maximize it.".into());
        }
        let path = self.settings_file();
        Ok(understand(&path, &read(&path)?)?.text(DEFAULT_THEME).as_deref() == Some(THEME))
    }

    fn set_look(&self, on: bool) -> Result<(), String> {
        if on {
            self.publish_theme();
            if !self.theme_file().is_file() {
                return Err("The look is not there yet. Run: claude-reporter plugin install".into());
            }
        }
        if self.has_look()? == on {
            return Ok(());
        }
        let at = iso(time::now());
        self.change_settings(|settings| {
            // No theme, but a time: that is T3 Code's own look.
            let changed = set(settings, DEFAULT_THEME, Json::string(if on { THEME } else { "" }));
            set(settings, DEFAULT_THEME_AT, Json::string(&at)) || changed
        })
    }

    /// Another one for each installation: T3 Code takes a folder only once, also if we have lost track of an older project.
    fn folder(&self, room: &Room) -> PathBuf {
        self.state_dir.join("t3").join(&room.id)
    }

    fn make_folder(&self, room: &Room) -> Result<PathBuf, String> {
        let folder = self.folder(room);
        std::fs::create_dir_all(&folder).and_then(|()| write_file(&folder.join("favicon.svg"), ICON, false)).map_err(|e| format!("Cannot write {}: {e}", folder.display()))?;
        Ok(folder)
    }

    fn room_file(&self) -> PathBuf {
        self.state_dir.join(ROOM_FILE)
    }

    fn room(&self) -> Option<Room> {
        let text = std::fs::read(self.room_file()).ok()?;
        let room: Room = serde_json::from_slice(&text).ok().or_else(|| self.lost_room())?;
        is_room_id(&room.id).then_some(room)
    }

    /// If the file is damaged, the folder of our project still has the name. Otherwise there would soon be two threads.
    fn lost_room(&self) -> Option<Room> {
        let mut folders = std::fs::read_dir(self.state_dir.join("t3")).ok()?.flatten();
        let id = folders.next()?.file_name().into_string().ok()?;
        folders.next().is_none().then_some(Room { id, is_begun: true, is_made: true, ..Room::default() })
    }

    fn remember(&self, room: &Room) -> Result<(), String> {
        let text = serde_json::to_string(room).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.state_dir).and_then(|()| write_file(&self.room_file(), &text, true)).map_err(|e| format!("Cannot write {}: {e}", self.room_file().display()))
    }

    fn settings_file(&self) -> PathBuf {
        self.t3_home.join("userdata").join("settings.json")
    }

    /// `change` returns false if there is nothing to do.
    fn change_settings(&self, change: impl Fn(&mut Json) -> bool) -> Result<(), String> {
        let path = self.settings_file();
        let _turn = Turn::take(&path)?;
        // The server does not wait for its turn. So look again just before writing, and a moment later whether it is still there.
        for _ in 0..8 {
            let before = read(&path)?;
            let mut settings = understand(&path, &before)?;
            if !change(&mut settings) {
                return Ok(());
            }
            let text = settings.pretty("\n") + "\n";
            if read(&path)? == before {
                write_file(&path, &text, false).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        Err("T3 Code is changing its settings right now. Please try again.".into())
    }
}

impl Server<'_> {
    fn of<'a>(t3_home: &'a Path, api: &'a T3Api) -> Server<'a> {
        Server { t3_home, api, is_old: api.is_old() }
    }

    /// Before 0.0.29, T3 Code had no address for a list or for one thread, only for everything with all chats. Its database says it as well.
    fn or_from_database(&self, answer: (u16, String), look: impl Fn() -> Option<(u16, String)>) -> (u16, String) {
        // It shows its own page for every address that it does not know.
        let is_missing = self.is_old && matches!(answer.0, 200 | 404) && !answer.1.contains("thread_not_found") && Json::parse(&answer.1).is_err();
        if is_missing { look().unwrap_or(answer) } else { answer }
    }

    fn read(&self, id: &str) -> Result<(u16, String), String> {
        let answer = self.api.http("GET", &format!("/api/orchestration/threads/{id}"), "")?;
        Ok(self.or_from_database(answer, || t3_threads::old_answers(self.t3_home, id)))
    }

    fn thread(&self, id: &str) -> Result<(u16, String), String> {
        let answer = self.read(id)?;
        // An old one says the same about a thread in the archive. Only if it does not come back from there, it is gone.
        let may_be_archived = self.is_old && answer.0 == 404 && answer.1.contains("thread_not_found");
        if may_be_archived && self.command(&Room { id: id.into(), ..Room::default() }, "thread.unarchive", Vec::new()).is_ok() { self.read(id) } else { Ok(answer) }
    }

    fn projects(&self) -> Result<(u16, String), String> {
        let answer = self.api.http("GET", if self.is_old { "/api/orchestration/shell" } else { "/api/projects" }, "")?;
        Ok(self.or_from_database(answer, || t3_threads::old_projects(self.t3_home)))
    }

    fn command(&self, room: &Room, kind: &str, more: Vec<(&'static str, Json)>) -> Result<(), String> {
        let mut members = vec![("threadId".into(), Json::string(&room.id))];
        members.extend(more.into_iter().map(|(name, value)| (Cow::from(name), value)));
        let mut command = with_id(room, kind, members);
        if self.is_old {
            make_old(&mut command);
        }
        call(self.api, "orchestration.dispatchCommand", command).map(drop)
    }

    /// An old T3 Code refuses a command that it does not know yet. That is None, and no problem: the thread is there without it.
    fn unless_unknown(&self, answer: Result<(), String>) -> Result<Option<()>, String> {
        match answer {
            Err(why) if self.is_old && !why.starts_with(t3_api::NO_ANSWER) && !why.starts_with(t3_api::NOT_REACHED) => Ok(None),
            other => other.map(Some),
        }
    }

    /// Whether T3 Code did it.
    fn project(&self, room: &Room, kind: &str, more: Vec<(&'static str, Json)>) -> Result<bool, String> {
        self.try_project(room, kind, more).map(|refusal| refusal.is_none())
    }

    /// Why T3 Code refused it, or None if it did it.
    fn try_project(&self, room: &Room, kind: &str, more: Vec<(&'static str, Json)>) -> Result<Option<String>, String> {
        let mut members = vec![("projectId".into(), Json::string(&room.id))];
        members.extend(more.into_iter().map(|(name, value)| (Cow::from(name), value)));
        let mut command = with_id(room, kind, members);
        if self.is_old {
            // It has no archive for projects.
            if kind == "project.update" {
                return Ok(Some(String::new()));
            }
            make_old(&mut command);
            return match call(self.api, "orchestration.dispatchCommand", command) {
                Ok(_) => Ok(None),
                Err(why) if why.starts_with(t3_api::NO_ANSWER) || why.starts_with(t3_api::NOT_REACHED) => Err(why),
                Err(why) => Ok(Some(why)),
            };
        }
        let (status, answer) = self.api.http("POST", "/api/projects/mutate", &command.compact())?;
        let why = || {
            let answer = Json::parse(&answer).unwrap_or(Json::Null);
            let why = ["message", "reason", "code"].iter().find_map(|name| answer.text(name)).unwrap_or_default();
            format!("({status}) {}", classroom_core::text::clean(&why, 200))
        };
        Ok((!(200..300).contains(&status)).then(why))
    }
}

fn with_id<'a>(room: &Room, kind: &str, mut members: Vec<(Cow<'a, str>, Json<'a>)>) -> Json<'a> {
    members.push(("type".into(), Json::string(kind)));
    // What makes the thread is done only once. All else can be refused now and be fine later, or be needed again, so there each attempt counts.
    let is_once = matches!(kind, "project.create" | "project.update" | "thread.create" | "thread.auto-settle.set");
    let attempt = if is_once { kind.to_owned() } else { new_id() };
    members.push(("commandId".into(), Json::string(&format!("{}-{attempt}", room.id))));
    Json::Object(members)
}

/// The same command as protocol 1 had it.
fn make_old(command: &mut Json) {
    let is_new = matches!(command.text("type").as_deref(), Some("project.create" | "thread.create"));
    let Json::Object(members) = command else { return };
    members.retain(|(name, _)| !["createdBy", "creationSource", "titleRenamed", "onlyIfUnused"].contains(&&**name));
    for (name, value) in members.iter_mut() {
        if name == "type" && *value == Json::string(RENAME) {
            *value = Json::string("thread.meta.update");
        }
    }
    if is_new {
        members.push(("createdAt".into(), Json::string(&iso(time::now()))));
    }
}

fn iso(time: time::Time) -> String {
    let now = time::utc(time);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z", now.year, now.month, now.day, now.hour, now.minute, now.second, now.ms)
}

/// T3 Code fills in the colours that are missing here with its own. These are those that it paints differently from its own list.
fn theme(room: &str) -> String {
    let colors = |list: &[(&'static str, &str)]| Json::Object(list.iter().map(|(role, color)| ((*role).into(), Json::string(color))).collect());
    let light = colors(&[("canvas", "#fcfcfc"), ("messageSurface", "#ebebed")]);
    let black = "#000000";
    let dark = colors(&[("canvas", black), ("chrome", black), ("toolbar", black), ("terminalBackground", black), ("messageSurface", "#1e1e1e")]);
    let theme = Json::Object(vec![
        ("name".into(), Json::string(THEME_NAME)),
        ("appearance".into(), Json::string("light")),
        ("colors".into(), light),
        ("variants".into(), Json::Object(vec![("dark".into(), dark)])),
        ("css".into(), Json::string(&THEME_CSS.replace("ROOM", room).replace('\r', ""))),
    ]);
    theme.pretty("\n") + "\n"
}

/// It becomes a part of addresses.
fn is_room_id(id: &str) -> bool {
    (1..=100).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// How each `new_id` begins.
const OUR_ID: &str = "classroom-";

pub fn new_id() -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    format!("{OUR_ID}{}", fingerprint::of(&format!("{} {}", now.as_nanos(), std::process::id()), 8).to_lowercase())
}

/// Only our own page, and nothing that could mean something else in a file of settings.
fn check(url: &str) -> Result<(), String> {
    let rest = url.strip_prefix("http://127.0.0.1:").or_else(|| url.strip_prefix("http://localhost:"));
    let fits = url.len() <= 2000 && url.chars().all(|c| c.is_ascii_graphic() && !"\"\\<>".contains(c));
    if fits && rest.is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())) { Ok(()) } else { Err("This is not an address on this computer.".into()) }
}

/// The thread in what T3 Code says about it. Protocol 1 had it one level higher.
fn thread_in<'a, 'b>(snapshot: &'a Json<'b>) -> Option<&'a Json<'b>> {
    snapshot.get("projection").unwrap_or(snapshot).get("thread")
}

/// None if it was deleted, too.
fn title_in(snapshot: &str) -> Option<String> {
    let snapshot = Json::parse(snapshot).ok()?;
    let thread = thread_in(&snapshot)?;
    if matches!(thread.get("deletedAt"), Some(Json::Text(_))) {
        return None;
    }
    thread.text("title").map(Cow::into_owned)
}

/// Where our thread is in T3 Code's list.
#[derive(PartialEq, Debug)]
struct Standing {
    is_deleted: bool,
    is_archived: bool,
    /// Settled or snoozed.
    is_resting: bool,
    is_pinned: bool,
    /// False if this T3 Code cannot pin at all.
    has_pins: bool,
    /// Its place among the pinned ones: a text, and the smallest is the first. Those without one come after all others.
    place: Option<String>,
}

impl Standing {
    fn of(thread: &Json) -> Standing {
        let has = |name: &str| matches!(thread.get(name), Some(Json::Text(_)));
        Standing {
            is_deleted: has("deletedAt"),
            is_archived: has("archivedAt"),
            is_resting: thread.text("settledOverride").as_deref() == Some("settled") || has("snoozedUntil"),
            is_pinned: has("pinnedAt"),
            has_pins: thread.get(t3_threads::HAS_PINS) != Some(&Json::Bool(false)),
            place: thread.text("pinOrderKey").map(Cow::into_owned),
        }
    }

    fn is_first(&self, others: &[String]) -> bool {
        self.place.as_ref().is_some_and(|place| others.iter().all(|other| place < other))
    }

    /// Also true if nothing can be done about it.
    fn is_in_place(&self, others: &[String]) -> bool {
        let is_first = || self.is_pinned && (self.is_first(others) || first_place(others).is_none());
        !self.is_deleted && !self.is_archived && !self.is_resting && (!self.has_pins || is_first())
    }
}

/// The place before all others, as T3 Code itself finds it (`pinOrderKey.ts`): halfway to the first one, in letters from a to z. A 0 in front
/// comes before all letters. None if the first one is not such a place.
fn first_place(others: &[String]) -> Option<String> {
    let Some(first) = others.iter().min() else { return Some("n".into()) };
    let (front, letters) = first.strip_prefix('0').map_or(("", first.as_str()), |rest| ("0", rest));
    if !letters.bytes().all(|b| b.is_ascii_lowercase()) || letters.is_empty() || letters.ends_with('a') {
        return None;
    }
    let rest = letters.trim_start_matches('a');
    let same = letters.strip_suffix(rest)?;
    let half = match rest.as_bytes() {
        [b'b'] => "an".into(),
        [b'b', ..] => "b".into(),
        [letter, ..] => char::from(b'a' + (letter - b'a').div_ceil(2)).to_string(),
        [] => return None,
    };
    Some(format!("{front}{same}{half}"))
}

/// How long our thread is left alone after it was put back so often.
fn pause_after(times: u32) -> Duration {
    times.checked_sub(AT_ONCE).map_or(Duration::ZERO, |more| LEAVE_ALONE * (1 << more.min(7)))
}

/// Also true if this is not clear: then nothing is deleted.
fn has_messages(snapshot: &str) -> bool {
    let snapshot = Json::parse(snapshot).unwrap_or(Json::Null);
    let is_used = |list: Option<&[Json]>| list.is_none_or(|l| !l.is_empty());
    match (snapshot.get("projection"), thread_in(&snapshot)) {
        (None, Some(thread)) => is_used(thread.list("messages")) || !matches!(thread.get("latestTurn"), Some(Json::Null)),
        (all, _) => ["messages", "runs"].into_iter().any(|name| is_used(all.and_then(|p| p.list(name)))),
    }
}

fn has_project(answer: &str, id: &str) -> bool {
    let answer = Json::parse(answer).unwrap_or(Json::Null);
    let is_it = |p: &Json| p.text("id").as_deref() == Some(id) && !matches!(p.get("deletedAt"), Some(Json::Text(_)));
    answer.list("projects").is_some_and(|list| list.iter().any(is_it))
}

/// Only if the list says so.
fn is_without((status, answer): &(u16, String), id: &str) -> bool {
    *status == 200 && Json::parse(answer).is_ok_and(|answer| answer.list("projects").is_some()) && !has_project(answer, id)
}

/// Whether there is a tab to keep, and those that show the page at an earlier address, where nobody answers any more, or that could not
/// load it because the helper did not run. T3 Code does not try that again by itself.
fn tabs_in(answer: &str, url: &str) -> (bool, Vec<String>) {
    let (count, old) = tabs_where(answer, |shown, failed| PORTS.contains(&shown) && (failed || Some(shown) != port_of(url)));
    (count > old.len(), old)
}

/// The number of all tabs, and those that show such a port of this computer.
fn tabs_where(answer: &str, is_wanted: impl Fn(u16, bool) -> bool) -> (usize, Vec<String>) {
    let answer = Json::parse(answer).unwrap_or(Json::Null);
    let all = answer.list("sessions").unwrap_or_default();
    let is_it = |tab: &&Json| {
        let Some(status) = tab.get("navStatus") else { return false };
        let port = status.text("url").and_then(|url| port_of(&url));
        port.is_some_and(|port| is_wanted(port, status.text("_tag").as_deref() == Some("LoadFailed")))
    };
    let wanted = all.iter().filter(is_it).filter_map(|tab| tab.text("tabId").map(Cow::into_owned));
    (all.len(), wanted.collect())
}

fn port_of(url: &str) -> Option<u16> {
    url.strip_prefix("http://127.0.0.1:")?.split('/').next()?.parse().ok()
}

/// Adds our action, or only gives it the right address: the person may have changed its name, icon and place in the list.
fn put_action(settings: &mut Json, url: &str) -> bool {
    let (mut found, mut changed) = (false, false);
    each_list(settings, |list| {
        for action in list.iter_mut().filter(|a| is_ours(a)) {
            found = true;
            let Json::Object(members) = action else { continue };
            match members.iter_mut().find(|m| is_name(&m.0, "previewUrl")) {
                Some((_, now)) if *now == Json::string(url) => {}
                Some((_, now)) => (*now, changed) = (Json::string(url), true),
                None => {
                    members.push(("previewUrl".into(), Json::string(url)));
                    changed = true;
                }
            }
        }
    });
    if found {
        return changed;
    }
    let action = Json::Object(vec![
        ("id".into(), Json::string(ACTION)),
        ("name".into(), Json::string("Classroom")),
        ("command".into(), Json::string(COMMAND)),
        ("icon".into(), Json::string("play")),
        ("runOnWorktreeCreate".into(), Json::Bool(false)),
        ("previewUrl".into(), Json::string(url)),
        ("autoOpenPreview".into(), Json::Bool(true)),
    ]);
    let Json::Object(members) = settings else { return false };
    match members.iter_mut().find(|m| is_name(&m.0, ACTIONS)) {
        Some((_, Json::List(list))) => list.push(action),
        Some((_, other)) => *other = Json::List(vec![action]), // `understand` lets only null through.
        None => members.push((ACTIONS.into(), Json::List(vec![action]))),
    }
    true
}

fn remove_action(settings: &mut Json) -> bool {
    let mut removed = false;
    each_list(settings, |list| {
        let before = list.len();
        list.retain(|a| !is_ours(a));
        removed |= list.len() < before;
    });
    if let (true, Json::Object(members)) = (removed, settings) {
        // As if we had never been there.
        members.retain(|m| !(is_name(&m.0, ACTIONS) && m.1 == Json::List(Vec::new())));
    }
    removed
}

/// Whether it was something else before.
fn set(settings: &mut Json, name: &'static str, value: Json<'static>) -> bool {
    let Json::Object(members) = settings else { return false };
    match members.iter_mut().find(|m| is_name(&m.0, name)) {
        Some((_, now)) if *now == value => return false,
        Some((_, now)) => *now = value,
        None => members.push((name.into(), value)),
    }
    true
}

/// Only if it is still ours. Without a published theme, T3 Code shows its own look.
fn forget_look(settings: &mut Json) -> bool {
    let is_ours = settings.text(DEFAULT_THEME).as_deref() == Some(THEME);
    if let (true, Json::Object(members)) = (is_ours, settings) {
        members.retain(|m| !is_name(&m.0, DEFAULT_THEME) && !is_name(&m.0, DEFAULT_THEME_AT));
    }
    is_ours
}

/// The list for all projects, and those of projects with their own: when the person changes the actions of a project, T3 Code
/// copies all into it, also ours.
fn each_list(settings: &mut Json, mut with: impl FnMut(&mut Vec<Json>)) {
    let Json::Object(members) = settings else { return };
    for (name, value) in members {
        match value {
            Json::List(list) if is_name(name, ACTIONS) => with(list),
            Json::Object(projects) if is_name(name, "projectScriptOverrides") => {
                projects.iter_mut().for_each(|(_, list)| if let Json::List(list) = list { with(list) });
            }
            Json::Object(projects) if is_name(name, "projectSettingsOverrides") => {
                for (_, project) in projects {
                    let Json::Object(settings) = project else { continue };
                    settings.iter_mut().filter(|s| is_name(&s.0, ACTIONS)).for_each(|(_, list)| if let Json::List(list) = list { with(list) });
                }
            }
            _ => {}
        }
    }
}

fn is_ours(action: &Json) -> bool {
    action.text("id").as_deref() == Some(ACTION)
}

fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && std::fs::symlink_metadata(path).is_err() => Ok(String::new()),
        Err(e) => Err(format!("Cannot read {}: {e}", path.display())),
    }
}

/// Refuses what it does not understand: it is the person's file.
fn understand<'a>(path: &Path, text: &'a str) -> Result<Json<'a>, String> {
    if text.trim().is_empty() {
        return Ok(Json::Object(Vec::new()));
    }
    let settings = Json::parse(text).map_err(|e| format!("{} is not valid JSON, so nothing was changed. {e}", path.display()))?;
    let Json::Object(members) = &settings else { return Err(format!("{} is not a JSON object. Nothing was changed.", path.display())) };
    let mut names: Vec<_> = members.iter().map(|m| decode(&m.0).unwrap_or(Cow::Borrowed(&m.0))).collect();
    names.sort_unstable();
    let is_clear = names.windows(2).all(|pair| pair[0] != pair[1]);
    if !is_clear || !matches!(settings.get(ACTIONS), None | Some(Json::Null | Json::List(_))) {
        return Err(format!("{} has an unexpected form. Nothing was changed.", path.display()));
    }
    Ok(settings)
}

/// The lock that T3 Code's own command takes before it writes the settings: a folder beside them.
struct Turn(PathBuf);

impl Turn {
    fn take(settings: &Path) -> Result<Turn, String> {
        let real = std::fs::canonicalize(settings).unwrap_or_else(|_| settings.into());
        let lock = real.with_file_name(".settings.json.lock");
        for _ in 0..50 {
            match std::fs::create_dir(&lock) {
                Ok(()) => return Ok(Turn(lock)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("Cannot write beside {}: {e}", settings.display())),
            }
            // Left behind by a program that was stopped. T3 Code waits as long.
            let age = std::fs::metadata(&lock).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
            if age.is_some_and(|age| age > Duration::from_secs(30)) {
                let _ = std::fs::remove_dir(&lock);
                continue;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("T3 Code is changing its settings right now. Please try again.".into())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[cfg(all(test, unix))]
pub(crate) use tests::open_chat;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process;
    use crate::testing::TempDir;

    const URL: &str = "http://127.0.0.1:48291/?k=0123abcd";

    #[test]
    fn a_message_is_what_the_windows_of_t3_code_send() {
        let made = message("t", "Use \"4242\"\nplease", "id-1").compact();
        let made: serde_json::Value = serde_json::from_str(&made).unwrap();
        let wanted = serde_json::json!({
            "type": "message.dispatch", "threadId": "t", "text": "Use \"4242\"\nplease", "commandId": "id-1-say", "messageId": "id-1-say", "createdBy": "user",
            "creationSource": "web", "attachments": [], "deliveryIntent": "auto", "dispatchMode": { "type": "start_immediately" },
        });
        assert_eq!(wanted, made);
    }

    /// Everything that `T3Api::connect` looks for.
    #[cfg(unix)]
    fn opened(home: &Path) -> std::net::TcpListener {
        use std::os::unix::fs::PermissionsExt;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        std::fs::create_dir_all(home.join("userdata")).unwrap();
        std::fs::write(home.join("userdata/environment-id"), "e").unwrap();
        std::fs::write(home.join("userdata/server-runtime.json"), format!(r#"{{"port":{}}}"#, listener.local_addr().unwrap().port())).unwrap();
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join("bin/t3"), "#!/bin/sh\necho x >> \"$T3CODE_HOME/keys\"\necho abcdefghijklmnopqrstuvwxyz\n").unwrap();
        std::fs::set_permissions(home.join("bin/t3"), std::fs::Permissions::from_mode(0o755)).unwrap();
        listener
    }

    /// A made-up T3 Code that takes commands until it has done all of `how`. The commands that it took are the result.
    #[cfg(unix)]
    pub(crate) fn open_chat(home: &Path, how: &'static [&str]) -> std::thread::JoinHandle<Vec<serde_json::Value>> {
        let listener = opened(home);
        std::thread::spawn(move || chat(listener, how))
    }

    /// It remembers commands as the real one does. `how`: what it does with each of them.
    #[cfg(unix)]
    fn chat(listener: std::net::TcpListener, how: &[&str]) -> Vec<serde_json::Value> {
        use std::io::{Read, Write};
        let (mut chat, mut refused, mut how) = (Vec::new(), Vec::new(), how.iter());
        let mut known: Vec<String> = Vec::new();
        while !how.as_slice().is_empty() {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            if !head.starts_with(b"GET /ws") {
                let about = r#"{"environmentId":"e","orchestrationProtocolVersion":2,"auth":{"bootstrapMethods":["desktop-bootstrap"]}}"#;
                write!(stream, "HTTP/1.0 200 OK\r\n\r\n{about}").unwrap();
                continue;
            }
            write!(stream, "HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap();
            let mut start = [0; 8];
            stream.read_exact(&mut start).unwrap();
            let mut content = vec![0; usize::from(u16::from_be_bytes([start[2], start[3]]))];
            stream.read_exact(&mut content).unwrap();
            let call: serde_json::Value = serde_json::from_slice(&content).unwrap();
            assert_eq!("orchestration.dispatchCommand", call["tag"]);
            let id = call["payload"]["commandId"].to_string();
            let fail = |why: &str| format!(r#"{{"_tag":"Failure","cause":[{{"_tag":"Fail","error":{{"message":"{why}"}}}}]}}"#);
            let exit = if refused.contains(&id) {
                fail("Command x was previously rejected: archived")
            } else if known.contains(&id) {
                r#"{"_tag":"Success"}"#.into()
            } else {
                let what = *how.next().unwrap();
                if what == "refuse" {
                    refused.push(id);
                    fail("Failed to dispatch.")
                } else {
                    known.push(id);
                    chat.push(call["payload"].clone());
                    if what == "break" {
                        continue; // It has the message, and ends before it says so.
                    }
                    r#"{"_tag":"Success"}"#.into()
                }
            };
            let answer = format!(r#"{{"_tag":"Exit","requestId":"1","exit":{exit}}}"#);
            stream.write_all(&[0x81, 126]).unwrap();
            stream.write_all(&(answer.len() as u16).to_be_bytes()).unwrap();
            stream.write_all(answer.as_bytes()).unwrap();
        }
        chat
    }

    #[cfg(unix)]
    #[test]
    fn an_answer_that_is_sent_again_arrives_only_once() {
        let (_temp, place) = rig(None);
        let home = &place.t3_home;
        let say = |words: &str, mark: &str| say_at(home, "t", words, mark, false);
        assert_eq!(Err(NOT_OPEN.into()), say("x", "1"));
        let server = open_chat(home, &["break", "refuse", "break", "take", "take"]);
        assert!(say("one", "1").unwrap_err().starts_with(t3_api::NO_ANSWER));
        assert_eq!(Ok(()), say("one", "1"), "it was there already");
        assert_eq!(Err("orchestration.dispatchCommand: Failed to dispatch.".into()), say("two", "2"));
        assert!(say("two", "2").unwrap_err().starts_with(t3_api::NO_ANSWER), "not refused for ever");
        assert_eq!(Ok(()), say("two", "2"));
        assert_eq!((Ok(()), Ok(())), (say("one", "3"), say("one", "")), "the same words as another answer");
        assert_eq!(vec!["one", "two", "one", "one"], server.join().unwrap().iter().map(|c| c["text"].as_str().unwrap()).collect::<Vec<_>>());
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_hangs_is_stopped_only_if_the_person_wants_it() {
        let (_temp, place) = rig(None);
        let server = open_chat(&place.t3_home, &["take", "take"]);
        for stops in [false, true] {
            assert_eq!(Ok(()), say_at(&place.t3_home, "t", "Run it in the background", "", stops));
        }
        assert_eq!(vec!["auto", "restart"], server.join().unwrap().iter().map(|c| c["deliveryIntent"].as_str().unwrap()).collect::<Vec<_>>());
    }

    #[cfg(unix)]
    #[test]
    fn a_side_question_goes_into_one_side_chat_and_never_into_the_thread() {
        let (_temp, place) = rig(None);
        let ask = || ask(&place.t3_home, "t-1", "Which port?", "7");
        assert_eq!(Err(NOT_OPEN.into()), ask());
        // The side chat is refused, then made without an answer, and the same with its message.
        let server = open_chat(&place.t3_home, &["refuse", "break", "refuse", "break"]);
        assert_eq!(Err("orchestration.dispatchCommand: Failed to dispatch.".into()), ask());
        assert!(ask().unwrap_err().starts_with(t3_api::NO_ANSWER));
        assert_eq!(Err("orchestration.dispatchCommand: Failed to dispatch.".into()), ask());
        assert!(ask().unwrap_err().starts_with(t3_api::NO_ANSWER));
        let took = server.join().unwrap();
        assert_eq!(2, took.len(), "one side chat and one message");
        let (side, id) = (took[0]["targetThreadId"].as_str().unwrap(), took[1]["messageId"].as_str().unwrap());
        assert!(side.starts_with(Aside::THREAD) && side.len() < 80 && side.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        // As in T3 Code's `forkSideChat`.
        let fork = serde_json::json!({
            "type": "thread.fork", "commandId": took[0]["commandId"], "createdBy": "user", "creationSource": "web", "sourceThreadId": "t-1",
            "targetThreadId": side, "sourcePoint": { "type": "latest_stable" }, "sideChat": true, "title": "By the way",
        });
        assert_eq!(fork, took[0]);
        let message = message(side, &Aside::prompt("Which port?"), id.trim_end_matches("-say")).compact();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&message).unwrap(), took[1]);
    }

    #[cfg(unix)]
    #[test]
    fn a_thread_is_settled_as_in_t3_code() {
        let (_temp, place) = rig(None);
        let settle = || settle(&place.t3_home, "t-1");
        assert_eq!(Err(NOT_OPEN.into()), settle());
        let server = open_chat(&place.t3_home, &["refuse", "take"]);
        assert_eq!(Err("orchestration.dispatchCommand: Failed to dispatch.".into()), settle(), "it works");
        assert_eq!(Ok(()), settle(), "it has finished, and what was refused before does not count");
        let took = server.join().unwrap();
        assert_eq!(vec![serde_json::json!({ "type": "thread.settle", "threadId": "t-1", "commandId": took[0]["commandId"] })], took);
        assert!(took[0]["commandId"].as_str().is_some_and(|id| id.len() > 10));
    }

    fn rig(settings: Option<&str>) -> (TempDir, Place) {
        let temp = TempDir::new();
        let place = Place { t3_home: temp.path("t3").into(), state_dir: temp.path("ours").into() };
        std::fs::create_dir_all(place.t3_home.join("userdata")).unwrap();
        if let Some(text) = settings {
            std::fs::write(place.t3_home.join("userdata/settings.json"), text).unwrap();
        }
        (temp, place)
    }

    #[test]
    fn the_person_is_told_whether_the_entry_is_there_and_what_to_do() {
        let (_temp, place) = rig(None);
        let says = |runs: bool, words: &str| assert!(place.whereabouts(runs).contains(words), "{words}: {}", place.whereabouts(runs));
        says(true, "not in T3 Code yet. Run the setup again.");
        place.want().unwrap();
        says(true, "because T3 Code is closed. Open it");
        says(false, "does not run, so nobody puts it there. Run the setup again");
        // The same length, so it stays a database.
        let mut database = include_bytes!("../testdata/old.sqlite").to_vec();
        while let Some(at) = database.windows(7).position(|w| w == b"thread:") {
            database[at + 6] = b'-';
        }
        std::fs::write(place.t3_home.join("userdata/state.sqlite"), database).unwrap();
        for (id, words) in [("thread-1", "is in the list of T3 Code."), ("thread-5", "is not in T3 Code yet, because")] {
            place.remember(&Room { id: id.into(), is_made: true, ..Room::default() }).unwrap();
            says(true, words);
        }
    }

    fn settings(place: &Place) -> String {
        std::fs::read_to_string(place.t3_home.join("userdata/settings.json")).unwrap()
    }

    #[test]
    fn placing_twice_and_leaving_restores_the_settings() {
        let original = "{\n  \"a\": 1.50,\n  \"defaultProjectScripts\": [\n    {\n      \"id\": \"dev\"\n    }\n  ],\n  \"z\": \"\\u00e9\"\n}\n";
        for before in [original, "{\n  \"a\": 1\n}\n"] {
            let (_temp, place) = rig(Some(before));
            place.place(URL).unwrap();
            let once = settings(&place);
            place.place(URL).unwrap();
            assert_eq!(once, settings(&place));
            assert_eq!(1, once.matches(ACTION).count());
            place.unplace().unwrap();
            assert_eq!(before, settings(&place));
            assert!(!place.t3_home.join("userdata/.settings.json.lock").exists());
            assert!(!place.room_file().exists());
            assert!(!place.theme_file().exists());
        }
    }

    #[test]
    fn a_new_address_keeps_what_the_person_changed_and_reaches_every_project() {
        let ours = r#"{"id":"claude-classroom","name":"Robots","icon":"test","previewUrl":"http://127.0.0.1:1/"}"#;
        let text = format!(
            r#"{{"defaultProjectScripts":[{ours},{{"id":"x"}}],"projectSettingsOverrides":{{"p":{{"b":2,"defaultProjectScripts":[{ours}]}}}},"projectScriptOverrides":{{"q":[{ours}],"r":null}}}}"#
        );
        let (_temp, place) = rig(Some(&text));
        place.place(URL).unwrap();
        let after = settings(&place);
        assert_eq!((3, 3, 0), (after.matches("Robots").count(), after.matches(URL).count(), after.matches("127.0.0.1:1/").count()));
        place.unplace().unwrap();
        let left = Json::parse(&settings(&place)).unwrap().compact();
        assert_eq!(r#"{"defaultProjectScripts":[{"id":"x"}],"projectSettingsOverrides":{"p":{"b":2,"defaultProjectScripts":[]}},"projectScriptOverrides":{"q":[],"r":null}}"#, left);
    }

    #[test]
    fn settings_that_are_not_understood_stay_as_they_are() {
        for bad in ["{", "[]", r#"{"defaultProjectScripts":{}}"#, r#"{"a":1,"\u0061":2}"#] {
            let (_temp, place) = rig(Some(bad));
            assert!(place.place(URL).unwrap().contains("Only the button"));
            assert!(place.unplace().is_err());
            assert_eq!(bad, settings(&place));
        }
    }

    #[test]
    fn a_new_window_is_told_from_a_server_that_was_started_again() {
        let (_temp, place) = rig(None);
        let file = place.t3_home.join("userdata/server-runtime.json");
        assert_eq!(None, t3_api::app(&place.t3_home));
        std::fs::write(&file, format!(r#"{{"pid":{},"port":1}}"#, std::process::id())).unwrap();
        let app = t3_api::app(&place.t3_home);
        assert!(app.is_some_and(process::is_alive), "whoever runs this test");
        let (now, before) = (Some(SystemTime::now()), SystemTime::now().checked_sub(HAS_JUST_STARTED));
        let mut keeper = Keeper::default();
        assert!(keeper.is_new(app, now));
        assert!(!keeper.is_new(app, before) && !keeper.is_new(app, None) && !keeper.is_new(None, now));
        keeper.app = app;
        assert!(!keeper.is_new(app, now) && keeper.is_new(app.map(|(id, start)| (id, start + 1)), now));
        keeper.has_started = true;
        assert!(keeper.has_started() && !keeper.has_started(), "once");
    }

    #[test]
    fn without_settings_they_are_made_and_the_room_waits_for_t3_code() {
        let (_temp, place) = rig(None);
        assert!(place.place(URL).unwrap().starts_with("Open T3 Code"));
        assert!(!place.room().unwrap().is_made);
        assert_eq!(Ok(()), Keeper::default().tend_at(&place, URL));
        place.unplace().unwrap();
        assert_eq!("{}\n", settings(&place));
    }

    #[test]
    fn a_room_that_was_made_is_not_forgotten_while_t3_code_is_closed() {
        let (_temp, place) = rig(None);
        place.place(URL).unwrap();
        place.remember(&Room { id: "classroom-1".into(), is_begun: true, is_made: true, ..Room::default() }).unwrap();
        place.set_look(true).unwrap();
        assert!(place.unplace().is_err());
        assert!(place.room().is_some());
        // Its settings can be changed all the same, also the look.
        assert_eq!("{}\n", settings(&place));
    }

    #[test]
    fn the_theme_only_touches_our_entry() {
        let (_temp, place) = rig(None);
        place.place(URL).unwrap();
        let text = std::fs::read_to_string(place.theme_file()).unwrap();
        let theme = Json::parse(&text).unwrap();
        let css = theme.text("css").unwrap();
        let ours = format!("[data-thread-item$=\":{}\"]", place.room().unwrap().id);
        // The outermost selectors: each starts with our entry, or with a page on which it is the open one.
        let page = format!("body:has({ours} [aria-current=\"page\"])");
        let hovered = format!("body:has({ours} > :is(:hover, :focus-visible)) [data-slot=\"tooltip-positioner\"]");
        let (mut depth, mut outside) = (0, String::new());
        for c in css.split("/*").map(|part| part.split_once("*/").map_or(part, |p| p.1)).collect::<String>().chars() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                c if depth == 0 => outside.push(c),
                _ => {}
            }
            if c == '}' && depth == 0 {
                outside.push(',');
            }
        }
        assert_eq!(0, depth);
        let mut brackets = 0;
        let is_between = |c: char| {
            brackets += i32::from(c == '(') - i32::from(c == ')');
            c == ',' && brackets == 0
        };
        let selectors: Vec<_> = outside.split(is_between).map(str::trim).filter(|s| !s.is_empty()).collect();
        assert!(selectors.len() > 5 && selectors.contains(&page.as_str()), "{selectors:?}");
        assert!(selectors.iter().all(|s| s.starts_with(&ours) || *s == page || *s == hovered || s.starts_with("@keyframes classroom-")), "{selectors:?}");
        // The colours look for the words of the name.
        assert!(css.contains("aria-label^=\"Classroom ·\""));
        for name in [title(1, 0, 0), title(2, 0, 0), title(0, 1, 0), title(0, 0, 1)] {
            assert!(css.contains(&format!("aria-label*=\"{}\"", &name[name.rfind(char::is_numeric).unwrap() + 1..])), "{name}");
        }
        assert!(!css.contains("url(") && !css.contains("@import"));
        // T3 Code's small player would draw unseen behind the button, for ever.
        assert!(css.contains("&:has([data-preview-mini-player]) [data-electron-browser-host] > [data-preview-rendering]"));
    }

    #[test]
    fn our_name_makes_way_for_one_of_the_person() {
        let all = [(0, 0, 0), (0, 0, 3), (0, 2, 3), (1, 0, 3), (1, 2, 0)].map(|(waiting, stopped, finished)| title(waiting, stopped, finished));
        assert_eq!(["Classroom", "Classroom · 3 finished", "Classroom · 2 stopped", "Classroom · 1 needs you", "Classroom · 3 need you"], all.each_ref().map(String::as_str));
        assert!(all.iter().all(|t| is_our_title(t)) && is_our_title(DELETED_TITLE) && !["Classrooms", "My room", "", "Classroom 2", "Classroom · x", "Classroom · 2 finished tasks", "Classroom ·"].into_iter().any(is_our_title));
        let thread = |more: &str| format!(r#"{{"projection":{{"thread":{{"title":"My room"{more}}}}}}}"#);
        assert_eq!(Some("My room".to_owned()), title_in(&thread("")));
        assert_eq!([None, None], [title_in(&thread(r#","deletedAt":"2026-01-01""#)), title_in("nonsense")]);
    }

    #[test]
    fn a_flood_of_news_is_not_a_flood_of_names() {
        let (_temp, place) = rig(None);
        place.place(URL).unwrap();
        std::fs::write(place.t3_home.join("userdata/server-runtime.json"), "{}").unwrap();
        let mut keeper = Keeper { seen: t3_api::last_start(&place.t3_home), ..Keeper::default() };
        let name = |keeper: &Keeper| keeper.named.as_ref().map(|(name, _)| name.clone());
        for n in 1..=50 {
            keeper.name_at(&place, &title(n, 0, 0)).unwrap();
        }
        assert_eq!(Some(title(NAMES_AT_ONCE as usize, 0, 0)), name(&keeper));
        keeper.names_until = keeper.names_until.and_then(|until| until.checked_sub(NAME_EVERY));
        keeper.name_at(&place, &title(50, 0, 0)).unwrap();
        assert_eq!(Some(title(50, 0, 0)), name(&keeper), "the newest one, once it is time");
        // The tab is only looked for when somebody has seen it and nobody does now. Without an answer, that is tried again later.
        assert!(!keeper.was_open && keeper.keep_tab(&place, URL, 0).is_ok() && !keeper.was_open);
        keeper.keep_tab(&place, URL, 1).unwrap();
        keeper.leave_until = None;
        keeper.keep_tab_at(&place, URL).unwrap();
        assert!(keeper.was_open && keeper.leave_until.is_some());
        // T3 Code starts again: its key and what was known are old.
        (keeper.seen, keeper.failures, keeper.leave_until) = (None, MAX_SILENCE, Some(Instant::now() + LEAVE_ALONE));
        keeper.tend_at(&place, URL).unwrap();
        assert!(keeper.seen.is_some() && keeper.named.is_none() && keeper.leave_until.is_none() && keeper.names_until.is_some());
    }

    #[test]
    fn the_look_is_only_taken_back_while_it_is_ours() {
        let before = "{\n  \"a\": 1\n}\n";
        let (_temp, place) = rig(Some(before));
        assert!(place.set_look(true).is_err()); // Nothing is installed.
        place.place(URL).unwrap();
        assert_eq!(Ok(false), place.has_look());
        place.set_look(true).unwrap();
        assert_eq!(Ok(true), place.has_look());
        let once = settings(&place);
        assert!(once.contains("\"defaultThemeSetAt\": \"20"));
        place.set_look(true).unwrap(); // T3 Code would change its look again, although the person may have chosen another one.
        assert!(place.place(URL).unwrap().contains("Open the classroom"));
        assert_eq!(once, settings(&place));
        place.set_look(false).unwrap();
        assert!(settings(&place).contains("\"defaultTheme\": \"\""));
        place.set_look(true).unwrap();
        place.unplace().unwrap();
        assert_eq!(before, settings(&place));

        place.place(URL).unwrap();
        place.set_look(true).unwrap();
        let other = settings(&place).replace("\"defaultTheme\": \"claude-classroom\"", "\"defaultTheme\": \"nightfall\"");
        std::fs::write(place.settings_file(), other).unwrap();
        place.unplace().unwrap();
        assert!(settings(&place).contains("nightfall") && settings(&place).contains(DEFAULT_THEME_AT));
    }

    #[test]
    fn a_lock_that_was_left_behind_or_is_held() {
        let (_temp, place) = rig(None);
        let path = place.t3_home.join("userdata/settings.json");
        let held = Turn::take(&path).unwrap();
        std::thread::scope(|s| {
            let other = s.spawn(|| place.change_settings(|settings| put_action(settings, URL)));
            std::thread::sleep(Duration::from_millis(150));
            assert!(!path.exists());
            drop(held);
            other.join().unwrap().unwrap();
        });
        assert!(settings(&place).contains(ACTION));
    }

    #[test]
    fn a_change_that_t3_code_writes_over_is_made_again() {
        let (_temp, place) = rig(Some("{}"));
        let path = place.t3_home.join("userdata/settings.json");
        std::thread::scope(|s| {
            s.spawn(|| {
                while !settings(&place).contains(ACTION) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                write_file(&path, r#"{"theirs":1}"#, false).unwrap();
            });
            place.change_settings(|settings| put_action(settings, URL)).unwrap();
        });
        assert!(settings(&place).contains(ACTION) && settings(&place).contains("theirs"));
    }

    #[test]
    fn only_addresses_of_this_computer() {
        assert!(check(URL).is_ok());
        for bad in ["", "http://127.0.0.1:/", "http://127.0.0.1.evil.com:1/", "https://127.0.0.1:1/", "http://127.0.0.1:1/ x", "http://127.0.0.1:1/\"", "file:///x"] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn whatever_the_person_does_to_our_thread_is_seen() {
        let stands = |more: &str, others: &[&str]| {
            let thread = format!(r#"{{"id":"x","archivedAt":null,"pinnedAt":"2026","settledOverride":"active","snoozedUntil":null{more}}}"#);
            Standing::of(&Json::parse(&thread).unwrap()).is_in_place(&others.iter().map(|o| (*o).to_owned()).collect::<Vec<_>>())
        };
        let first = r#","pinOrderKey":"n""#;
        assert!(stands(first, &[]) && stands(first, &["t", "z"]));
        assert!(!stands(first, &["t", "g"]) && !stands(first, &["n"]) && !stands("", &[]), "another one is, or can be, above it");
        assert!(stands(first, &["a"]), "nothing fits above that one");
        let thread = |more: &str| Standing::of(&Json::parse(&format!("{{{more}}}")).unwrap()).is_in_place(&[]);
        assert!(!thread(r#""deletedAt":"2026","pinnedAt":"2026","pinOrderKey":"n""#));
        assert!(!thread("") && !thread(r#""pinnedAt":null"#));
        for away in [r#""archivedAt":"2026""#, r#""settledOverride":"settled""#, r#""snoozedUntil":"2027""#] {
            assert!(!thread(&format!(r#""pinnedAt":"2026",{away}"#)), "{away}");
        }
        assert!(!has_messages(r#"{"projection":{"messages":[],"runs":[]}}"#));
        assert!(has_messages("nonsense"));
        let projects = r#"{"projects":[{"id":"a","deletedAt":null},{"id":"b","deletedAt":"2026"}]}"#;
        assert_eq!([true, false, false], ["a", "b", "c"].map(|id| has_project(projects, id)));
        assert!(has_messages(r#"{"projection":{"messages":[{}],"runs":[]}}"#));
    }

    #[test]
    fn there_is_always_a_place_above_the_first() {
        let above = |first: &str| first_place(&["zz".into(), first.into()]);
        // What T3 Code's own `pinOrderKeyBetween(null, …)` answers.
        let known = [("n", "h"), ("d", "c"), ("c", "b"), ("b", "an"), ("bk", "b"), ("ab", "aan"), ("aan", "aah"), ("0n", "0h"), ("0b", "0an")];
        for (first, wanted) in known {
            assert_eq!(Some(wanted), above(first).as_deref(), "{first}");
        }
        assert_eq!(Some("n".into()), first_place(&[]));
        for bad in ["", "0", "a", "ba", "N", "n1", "00", "\u{e9}"] {
            assert_eq!(None, first_place(&[bad.into()]), "{bad}");
        }
        let mut first = "n".to_owned();
        for _ in 0..200 {
            let next = first_place(std::slice::from_ref(&first)).unwrap();
            assert!(next < first);
            first = next;
        }
    }

    /// A made-up T3 Code with our thread, which does what it is told, or refuses. It writes down the commands.
    #[cfg(unix)]
    #[derive(Default)]
    struct FakeT3 {
        thread: serde_json::Value,
        others: Vec<String>,
        has_tab: bool,
        refuses: bool,
        /// The commands that it has refused, and will refuse for ever.
        refused: Vec<String>,
        /// It says that it makes projects, and has none: the person has deleted them.
        has_no_projects: bool,
        ids: Vec<String>,
        done: Vec<String>,
        projects: Vec<String>,
        /// It says that it makes threads, and never shows them.
        is_strange: bool,
        /// The person has started a thread of their own in our project.
        has_more: bool,
        /// It speaks protocol 1, as before version 0.1.
        is_old: bool,
        /// It answers with its page where later ones have a list or a thread.
        has_no_lists: bool,
        /// Commands that this version does not know yet.
        lacks: Vec<&'static str>,
        /// The lock of the installation, and whether it was held whenever something was made or deleted.
        lock: PathBuf,
        was_locked: Vec<bool>,
    }

    #[cfg(unix)]
    impl FakeT3 {
        fn start(place: &Place, thread: serde_json::Value) -> std::sync::Arc<std::sync::Mutex<FakeT3>> {
            let listener = opened(&place.t3_home);
            let lock = place.state_dir.join("install.lock");
            let t3 = std::sync::Arc::new(std::sync::Mutex::new(FakeT3 { thread, lock, ..FakeT3::default() }));
            let served = t3.clone();
            std::thread::spawn(move || FakeT3::serve(&served, &listener));
            t3
        }

        fn note_lock(&mut self) {
            self.was_locked.push(matches!(lock_file(&self.lock), Ok(None)));
        }

        fn call(&mut self, method: &str, payload: &serde_json::Value) -> Result<String, &'static str> {
            match method {
                "preview.list" if self.lacks.contains(&"preview.list") => return Err(t3_api::NOT_KNOWN),
                "preview.list" if self.has_tab => {
                    return Ok(format!(r#"{{"sessions":[{{"tabId":"a","navStatus":{{"_tag":"Success","url":"{URL}"}}}}]}}"#));
                }
                "preview.list" => return Ok(r#"{"sessions":[]}"#.into()),
                "preview.close" => {
                    self.has_tab = false;
                    self.done.push("close".into());
                    return Ok("{}".into());
                }
                "preview.open" => {
                    self.has_tab = true;
                    self.done.push("open".into());
                    return Ok("{}".into());
                }
                _ => {}
            }
            let (id, kind) = (payload["commandId"].to_string(), payload["type"].as_str().unwrap());
            if self.lacks.contains(&kind) {
                return Err("");
            }
            if self.refused.contains(&id) {
                return Err("Command x was previously rejected: No.");
            }
            assert!(!self.ids.contains(&id), "T3 Code does no command twice");
            self.ids.push(id);
            self.done.push(kind.trim_start_matches("thread.").into());
            if self.is_old {
                assert!(["createdBy", "creationSource", "titleRenamed", "onlyIfUnused"].iter().all(|name| payload[name].is_null()));
                assert_eq!(kind.ends_with(".create"), payload["createdAt"].as_str().is_some_and(|at| time::parse(at).is_some()));
                match kind {
                    "project.create" => self.projects.push(payload["projectId"].as_str().unwrap().into()),
                    "project.delete" if self.has_more => return Err("Project is not empty."),
                    "project.delete" => self.projects.clear(),
                    "thread.meta.update" => self.thread["title"] = payload["title"].clone(),
                    _ => {}
                }
                if kind.starts_with("project.") || kind == "thread.meta.update" {
                    return Ok("{}".into());
                }
            }
            let is_archived = !self.thread["archivedAt"].is_null() && kind != "thread.create";
            if self.refuses || is_archived != (kind == "thread.unarchive") {
                self.refused.push(payload["commandId"].to_string());
                return Err("No.");
            }
            match kind {
                "thread.unarchive" => self.thread["archivedAt"] = serde_json::Value::Null,
                "thread.pin" => {
                    if self.thread["pinnedAt"].is_null() {
                        self.thread["pinOrderKey"] = payload["orderKey"].clone();
                    }
                    self.thread["pinnedAt"] = "2026".into();
                    self.thread["settledOverride"] = "active".into();
                    self.thread["snoozedUntil"] = serde_json::Value::Null;
                }
                "thread.create" => {
                    self.note_lock();
                    self.thread = serde_json::json!({ "title": payload["title"], "id": payload["threadId"], "settledOverride": "active" });
                }
                "thread.auto-settle.set" => {}
                "thread.unsettle" if payload["reason"] == "user" => self.thread["settledOverride"] = "active".into(),
                "thread.delete" => self.thread["deletedAt"] = "2026".into(),
                "thread.pin.reorder" => self.thread["pinOrderKey"] = payload["orderKey"].clone(),
                other => panic!("{other}"),
            }
            Ok("{}".into())
        }

        fn serve(me: &std::sync::Mutex<FakeT3>, listener: &std::net::TcpListener) {
            use std::io::{Read, Write};
            for mut stream in listener.incoming().flatten() {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                if !head.starts_with(b"GET /ws") {
                    let head = String::from_utf8(head).unwrap();
                    let size = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse().ok()));
                    let mut body = vec![0; size.unwrap_or(0)];
                    stream.read_exact(&mut body).unwrap();
                    let mut me = me.lock().unwrap();
                    if me.is_old {
                        assert!(!head.contains(" /api/projects"), "protocol 1 has no such thing");
                    }
                    if head.starts_with("POST /api/projects/mutate") {
                        let act: serde_json::Value = serde_json::from_slice(&body).unwrap();
                        let (id, kind) = (act["projectId"].as_str().unwrap().to_owned(), act["type"].as_str().unwrap());
                        me.done.push(kind.into());
                        me.note_lock();
                        let is_fine = match kind {
                            "project.create" => {
                                if !me.projects.contains(&id) && !me.has_no_projects {
                                    me.projects.push(id);
                                }
                                true
                            }
                            // It deletes a project that is not there, or that holds threads, for nobody. Deleted threads do not count.
                            "project.delete" => {
                                let is_there = me.projects.contains(&id) && !me.has_more;
                                me.projects.retain(|p| *p != id || !is_there);
                                is_there
                            }
                            _ => true,
                        };
                        if !is_fine {
                            write!(stream, "HTTP/1.0 400 Bad Request\r\n\r\n{{\"code\":\"invalid_request\"}}").unwrap();
                            continue;
                        }
                    }
                    if me.has_no_lists && head.starts_with("GET /api/orchestration/") {
                        write!(stream, "HTTP/1.0 200 OK\r\n\r\n<!doctype html>").unwrap();
                        continue;
                    }
                    // The same answer for one that was deleted just now and for one that it has never seen.
                    let is_shown = !me.is_strange && me.thread["deletedAt"].is_null() && !(me.is_old && !me.thread["archivedAt"].is_null());
                    if !is_shown && head.starts_with("GET /api/orchestration/threads/") {
                        let body = r#"{"_tag":"EnvironmentResourceNotFoundError","code":"not_found","reason":"thread_not_found","traceId":"1"}"#;
                        write!(stream, "HTTP/1.0 404 Not Found\r\n\r\n{body}").unwrap();
                        continue;
                    }
                    let thread = me.thread.clone();
                    let projects: Vec<_> = me.projects.iter().map(|id| serde_json::json!({ "id": id })).collect();
                    let mut about = serde_json::json!({
                        "environmentId": "e", "orchestrationProtocolVersion": 2, "auth": {"bootstrapMethods": ["desktop-bootstrap"]},
                        "projection": {"thread": thread, "messages": [], "runs": []}, "projects": projects,
                    });
                    if me.is_old {
                        about["orchestrationProtocolVersion"] = 1.into();
                        about["serverVersion"] = "0.0.45".into();
                        about["thread"] = about["projection"]["thread"].take();
                        (about["thread"]["messages"], about["thread"]["latestTurn"]) = (serde_json::json!([]), serde_json::Value::Null);
                        about.as_object_mut().unwrap().remove("projection");
                    }
                    write!(stream, "HTTP/1.0 200 OK\r\n\r\n{about}").unwrap();
                    continue;
                }
                write!(stream, "HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap();
                // The mask, which is zero, follows the size.
                let mut start = [0; 2];
                stream.read_exact(&mut start).unwrap();
                let mut size = usize::from(start[1] & 0x7f);
                let mut rest = vec![0; if size == 126 { 6 } else { 4 }];
                stream.read_exact(&mut rest).unwrap();
                if size == 126 {
                    size = usize::from(u16::from_be_bytes([rest[0], rest[1]]));
                }
                let mut content = vec![0; size];
                stream.read_exact(&mut content).unwrap();
                let call: serde_json::Value = serde_json::from_slice(&content).unwrap();
                let exit = match me.lock().unwrap().call(call["tag"].as_str().unwrap(), &call["payload"]) {
                    Ok(value) => format!(r#"{{"_tag":"Success","value":{value}}}"#),
                    Err(why) => format!(r#"{{"_tag":"Failure","cause":[{{"_tag":"Fail","error":{{"message":"{why}"}}}}]}}"#),
                };
                let answer = format!(r#"{{"_tag":"Exit","requestId":"1","exit":{exit}}}"#);
                stream.write_all(&[0x81, 126]).unwrap();
                stream.write_all(&(answer.len() as u16).to_be_bytes()).unwrap();
                stream.write_all(answer.as_bytes()).unwrap();
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn our_thread_always_comes_back_to_the_top() {
        let (_temp, place) = rig(None);
        let home = &place.t3_home;
        // As a version before this one left it, and settled by the person since then.
        std::fs::create_dir_all(&place.state_dir).unwrap();
        std::fs::write(place.room_file(), r#"{"id":"classroom-1","is_begun":true,"is_made":true}"#).unwrap();
        let t3 = FakeT3::start(&place, serde_json::json!({"settledOverride": "settled"}));
        let mut keeper = Keeper::default();
        keeper.tend_at(&place, URL).unwrap();
        let done = || std::mem::take(&mut t3.lock().unwrap().done).join(" ");
        assert_eq!("pin open", done());
        let guard = |keeper: &mut Keeper| {
            keeper.in_place = None;
            keeper.guard_at(&place, URL, |_| {
                let t3 = t3.lock().unwrap();
                Some((t3.thread.to_string(), t3.others.clone()))
            })
        };
        let change = |name: &str, value: &str| t3.lock().unwrap().thread[name] = serde_json::from_str(value).unwrap();
        guard(&mut keeper).unwrap();
        assert_eq!("", done());
        // Nothing is read while the database stays as it is.
        keeper.guard_at(&place, URL, |_| panic!()).unwrap();

        for (name, value, wanted) in [("archivedAt", "\"2026\"", "unarchive"), ("snoozedUntil", "\"2027\"", "pin"), ("pinnedAt", "null", "pin")] {
            change(name, value);
            guard(&mut keeper).unwrap();
            assert_eq!(wanted, done());
        }
        // All at once, and the tab is gone too.
        change("archivedAt", "\"2026\"");
        change("settledOverride", "\"settled\"");
        change("pinnedAt", "null");
        t3.lock().unwrap().has_tab = false;
        guard(&mut keeper).unwrap();
        assert_eq!("unarchive pin open", done());

        // It is refused, and then waits.
        change("pinnedAt", "null");
        t3.lock().unwrap().refuses = true;
        assert!(guard(&mut keeper).is_err());
        assert_eq!("pin pin", done(), "the second one with a new key");
        guard(&mut keeper).unwrap();
        assert_eq!("", done());
        t3.lock().unwrap().refuses = false;
        keeper.leave_until = None;
        guard(&mut keeper).unwrap();
        assert_eq!("pin", done());

        // Something always undoes it: soon the pauses are long.
        for times in keeper.put_back.unwrap().0..AT_ONCE {
            assert_eq!(times, keeper.put_back.unwrap().0);
            change("pinnedAt", "null");
            guard(&mut keeper).unwrap();
            assert_eq!("pin", done());
        }
        change("pinnedAt", "null");
        guard(&mut keeper).unwrap();
        assert_eq!("", done());
        let ago = |seconds: u64| Instant::now().checked_sub(Duration::from_secs(seconds));
        if let Some(at) = ago(21) {
            keeper.put_back = Some((AT_ONCE, at));
            guard(&mut keeper).unwrap();
            assert_eq!(("pin".into(), AT_ONCE + 1), (done(), keeper.put_back.unwrap().0));
        }
        change("pinnedAt", "null");
        if let Some(at) = ago(601) {
            keeper.put_back = Some((AT_ONCE + 1, at));
            guard(&mut keeper).unwrap();
            assert_eq!(("pin".into(), 1), (done(), keeper.put_back.unwrap().0), "a quiet time makes it quick again");
        }

        // Another one is pinned above it.
        keeper.put_back = None;
        change("pinnedAt", "\"2026\"");
        change("pinOrderKey", "\"n\"");
        t3.lock().unwrap().others = vec!["h".into(), "t".into()];
        std::fs::write(home.join("userdata/statev2.sqlite"), include_bytes!("../testdata/pins.sqlite")).unwrap();
        // A T3 Code that does not know this still gets the name and the tab.
        t3.lock().unwrap().refuses = true;
        guard(&mut keeper).unwrap();
        assert_eq!(("pin.reorder".into(), None), (done(), keeper.leave_until));
        t3.lock().unwrap().refuses = false;
        guard(&mut keeper).unwrap();
        assert_eq!("pin.reorder", done());
        assert_eq!("e", t3.lock().unwrap().thread["pinOrderKey"]);

    }

    /// As if the helper runs, and T3 Code has our thread since its start.
    #[cfg(unix)]
    fn with_thread() -> (TempDir, Place, std::sync::Arc<std::sync::Mutex<FakeT3>>, Keeper) {
        let (temp, place) = rig(None);
        let t3 = FakeT3::start(&place, serde_json::Value::Null);
        place.place(URL).unwrap();
        let mut keeper = Keeper::default();
        keeper.tend_at(&place, URL).unwrap();
        assert!(place.room().unwrap().is_made && keeper.seen.is_some());
        t3.lock().unwrap().done.clear();
        t3.lock().unwrap().was_locked.clear();
        (temp, place, t3, keeper)
    }

    #[cfg(unix)]
    const ANEW: &str = "project.delete project.create create auto-settle.set project.update pin open";

    /// The next look of the helper, with what T3 Code's database says.
    #[cfg(unix)]
    fn look_again(keeper: &mut Keeper, place: &Place, t3: &std::sync::Mutex<FakeT3>) -> (Result<(), String>, String) {
        (keeper.in_place, keeper.leave_until, keeper.put_back) = (None, None, None);
        let result = keeper.guard_at(place, URL, |_| Some((t3.lock().unwrap().thread.to_string(), Vec::new())));
        (result, std::mem::take(&mut t3.lock().unwrap().done).join(" "))
    }

    /// T3 Code takes the tabs of a deleted thread away as well.
    #[cfg(unix)]
    fn delete(t3: &std::sync::Mutex<FakeT3>) {
        let mut t3 = t3.lock().unwrap();
        (t3.thread["deletedAt"], t3.thread["title"], t3.has_tab) = ("2026".into(), DELETED_TITLE.into(), false);
    }

    #[cfg(unix)]
    #[test]
    fn a_deleted_thread_is_made_again_with_all_that_belongs_to_it() {
        let (_temp, place, t3, mut keeper) = with_thread();
        // The person can delete the project together with its thread.
        for with_project in [false, true] {
            let before = place.room().unwrap();
            keeper.named = Some((TITLE.into(), Instant::now()));
            delete(&t3);
            if with_project {
                t3.lock().unwrap().projects.clear();
            }
            assert_eq!((Ok(()), ANEW.into()), look_again(&mut keeper, &place, &t3));
            let room = place.room().unwrap();
            assert!(room.is_made && room.id != before.id && room.lost == 0 && keeper.named.is_none());
            assert_eq!(vec![room.id.clone()], t3.lock().unwrap().projects);
            assert!(!place.folder(&before).exists() && place.folder(&room).exists());
            let theme = std::fs::read_to_string(place.theme_file()).unwrap();
            assert!(theme.contains(&room.id) && !theme.contains(&before.id), "the look belongs to the new one");
            assert_eq!((Ok(()), String::new()), look_again(&mut keeper, &place, &t3), "only once");
        }
        // It has the name that the person gave it, and not ours. One of ours is not kept.
        for (name, next) in [("My room", "My room"), ("Classroom · 2 finished", "Classroom")] {
            t3.lock().unwrap().thread["title"] = name.into();
            look_again(&mut keeper, &place, &t3).0.unwrap();
            delete(&t3);
            look_again(&mut keeper, &place, &t3).0.unwrap();
            assert_eq!(next, t3.lock().unwrap().thread["title"]);
        }
        // An older version took the title of a deleted thread for their own name. It becomes ours again.
        let mut damaged = place.room().unwrap();
        damaged.name = DELETED_TITLE.into();
        place.remember(&damaged).unwrap();
        t3.lock().unwrap().thread["title"] = DELETED_TITLE.into();
        look_again(&mut keeper, &place, &t3).0.unwrap();
        assert_eq!("", place.room().unwrap().name);
        delete(&t3);
        look_again(&mut keeper, &place, &t3).0.unwrap();
        assert_eq!("Classroom", t3.lock().unwrap().thread["title"]);
        // Their own thread in our project stays, with its folder.
        let before = place.room().unwrap();
        t3.lock().unwrap().has_more = true;
        delete(&t3);
        assert_eq!((Ok(()), ANEW.into()), look_again(&mut keeper, &place, &t3));
        assert!(place.folder(&before).exists() && t3.lock().unwrap().projects.contains(&before.id));
        t3.lock().unwrap().has_more = false;
        // Also by an installation, or at the next start, if a version before this one had left it deleted.
        for by_helper in [false, true] {
            delete(&t3);
            std::fs::write(place.room_file(), format!(r#"{{"id":"{}","is_begun":true,"is_made":true}}"#, place.room().unwrap().id)).unwrap();
            if by_helper {
                Keeper::default().tend_at(&place, URL).unwrap();
            } else {
                assert!(place.place(URL).unwrap().starts_with("Click \"Classroom\" at the top"));
            }
            assert_eq!(ANEW, std::mem::take(&mut t3.lock().unwrap().done).join(" "));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_new_thread_that_could_not_be_made_at_once_is_tried_again() {
        let (_temp, place, t3, mut keeper) = with_thread();
        delete(&t3);
        t3.lock().unwrap().refuses = true;
        assert_eq!(Err("orchestration.dispatchCommand: No.".into()), look_again(&mut keeper, &place, &t3).0);
        let first = place.room().unwrap();
        assert!(!first.is_made);
        // It remembers that it has refused this one, so another one is made next time, and nothing is left of the first.
        t3.lock().unwrap().refuses = false;
        assert!(look_again(&mut keeper, &place, &t3).0.unwrap_err().contains(REJECTED));
        assert_eq!((Ok(()), "project.create create auto-settle.set project.update pin open".into()), look_again(&mut keeper, &place, &t3));
        let room = place.room().unwrap();
        assert!(room.is_made && room.lost == 0 && room.id != first.id && !place.folder(&first).exists());
        assert_eq!(vec![room.id], t3.lock().unwrap().projects);
        // The same without a project, but not for ever.
        delete(&t3);
        t3.lock().unwrap().has_no_projects = true;
        let ids: std::collections::BTreeSet<_> = (0..10).map(|_| {
            assert_eq!(Err(NO_PROJECT.into()), look_again(&mut keeper, &place, &t3).0);
            place.room().unwrap().id
        }).collect();
        assert!(ids.len() <= MOST_LOST as usize);
        t3.lock().unwrap().has_no_projects = false;
        assert!(look_again(&mut keeper, &place, &t3).0.is_ok() && place.room().unwrap().is_made);
    }

    #[cfg(unix)]
    #[test]
    fn a_strange_t3_code_does_not_get_more_and_more_threads() {
        let (_temp, place, t3, mut keeper) = with_thread();
        delete(&t3);
        t3.lock().unwrap().is_strange = true;
        let mut made = 0;
        for _ in 0..10 {
            let (result, done) = look_again(&mut keeper, &place, &t3);
            // What the database says is not what it answers.
            delete(&t3);
            assert_eq!(Err(NOT_KEPT.into()), result);
            made += done.matches("project.create").count();
        }
        assert_eq!(MOST_LOST as usize, made);
        // Whoever installs again wants it.
        t3.lock().unwrap().is_strange = false;
        assert!(place.place(URL).unwrap().starts_with("Click \"Classroom\" at the top"));
        assert_eq!(Some((true, 0)), place.room().map(|room| (room.is_made, room.lost)));
    }

    #[cfg(unix)]
    #[test]
    fn nobody_makes_a_thread_at_the_same_time_as_somebody_else() {
        let (_temp, place, t3, mut keeper) = with_thread();
        delete(&t3);
        let installation = place.take_turn().unwrap();
        assert!(installation.0.is_some() && place.take_turn().is_none());
        assert_eq!((Ok(()), String::new()), look_again(&mut keeper, &place, &t3));
        keeper.keep_tab_at(&place, URL).unwrap();
        Keeper::default().tend_at(&place, URL).unwrap();
        assert!(t3.lock().unwrap().done.is_empty());
        drop(installation);
        assert_eq!((Ok(()), ANEW.into()), look_again(&mut keeper, &place, &t3));
        let was_locked = std::mem::take(&mut t3.lock().unwrap().was_locked);
        assert!(was_locked.len() == 4 && was_locked.iter().all(|l| *l), "an installation or a removal waits for the helper: {was_locked:?}");
    }

    #[cfg(unix)]
    #[test]
    fn nothing_comes_back_after_a_removal() {
        for is_deleted in [false, true] {
            let (_temp, place, t3, mut keeper) = with_thread();
            if is_deleted {
                delete(&t3);
            }
            assert_eq!(Ok("Claude Classroom is no longer in T3 Code.".into()), place.unplace());
            assert_eq!(if is_deleted { "project.delete" } else { "delete project.delete" }, std::mem::take(&mut t3.lock().unwrap().done).join(" "));
            assert!(t3.lock().unwrap().projects.is_empty() && !place.state_dir.join("t3").exists() && !place.theme_file().exists());
            assert_eq!((Ok(()), String::new()), look_again(&mut keeper, &place, &t3));
            keeper.was_open = true;
            keeper.keep_tab_at(&place, URL).unwrap();
            Keeper::default().tend_at(&place, URL).unwrap();
            assert!(t3.lock().unwrap().done.is_empty() && !place.room_file().exists() && !place.theme_file().exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_click_gets_only_one_key_to_uncover_a_chat() {
        let (_temp, place, t3, _) = with_thread();
        let keys = || std::fs::read_to_string(place.t3_home.join("keys")).unwrap().lines().count();
        let (before, mut tabs) = (keys(), Tabs::default());
        for _ in 0..3 {
            t3.lock().unwrap().has_tab = true;
            let found = tabs.covers_at(&place, URL, "t").unwrap();
            assert_eq!(vec!["a".to_owned()], found);
            tabs.uncover_at(&place, "t", &found).unwrap();
            assert_eq!(Ok(Vec::new()), tabs.covers_at(&place, URL, "t"));
        }
        assert_eq!(("close close close".into(), before + 1), (t3.lock().unwrap().done.join(" "), keys()));
        // Never the one of our own thread.
        t3.lock().unwrap().has_tab = true;
        assert_eq!(Ok(Vec::new()), tabs.covers_at(&place, URL, &place.room().unwrap().id));
        // T3 Code has started again, with another port.
        let again = FakeT3::start(&place, serde_json::Value::Null);
        tabs.0 .0.as_mut().unwrap().1 = Instant::now().checked_sub(KEEP_KEY).unwrap();
        assert_eq!(Ok(Vec::new()), tabs.covers_at(&place, URL, "t"));
        assert!(!again.lock().unwrap().has_tab);
    }

    /// Tried with a real 0.0.45, too: `plugin/t3/README.md`.
    #[cfg(unix)]
    #[test]
    fn a_t3_code_from_before_protocol_2_gets_the_same_thread() {
        let (_temp, place) = rig(None);
        place.want().unwrap();
        let t3 = FakeT3::start(&place, serde_json::Value::Null);
        t3.lock().unwrap().is_old = true;
        let (api, version) = about(&place.t3_home).unwrap();
        assert_eq!("0.0.45", version);
        let api = api.speaking(true);
        let done = || std::mem::take(&mut t3.lock().unwrap().done).join(" ");
        assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
        assert_eq!("project.create create auto-settle.set pin open", done());
        assert!(settings(&place).contains(ACTION), "T3 Code may have come after the installation");
        let room = place.room().unwrap();
        assert!(room.is_made && t3.lock().unwrap().projects == vec![room.id.clone()]);
        assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
        assert_eq!("", done());
        Server::of(&place.t3_home, &api).command(&room, RENAME, vec![("title", Json::string("Classroom · 1 stopped"))]).unwrap();
        assert_eq!("meta.update", done());
        assert_eq!("Classroom · 1 stopped", t3.lock().unwrap().thread["title"]);
        // Deleted by the person, once with a thread of their own beside it.
        for has_more in [true, false] {
            delete(&t3);
            t3.lock().unwrap().has_more = has_more;
            assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
            assert_eq!("unarchive project.delete project.create create auto-settle.set pin open", done(), "it could have been in the archive");
        }
        let room = place.room().unwrap();
        t3.lock().unwrap().thread["archivedAt"] = "2026".into();
        assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
        assert_eq!(("unarchive".to_owned(), room.id), (done(), place.room().unwrap().id));
        // Its themes have no CSS, so theirs is not replaced for nothing.
        assert!(place.has_look().is_err() && place.set_look(true).is_err());
        let (_, answer) = Server::of(&place.t3_home, &api).thread("x").unwrap();
        assert!(!has_messages(&answer) && title_in(&answer).is_some());
        for used in [r#"{"thread":{"messages":[{}],"latestTurn":null}}"#, r#"{"thread":{"messages":[],"latestTurn":{}}}"#, r#"{"thread":{}}"#, "{}", ""] {
            assert!(has_messages(used), "{used}");
        }
    }

    /// As the real 0.0.28 is: it answers with its page instead of a list or a thread, cannot pin, and only its database says what there is.
    /// Four threads are not to be touched there: of another project, deleted, renamed, and one in which the person wrote.
    #[cfg(unix)]
    #[test]
    fn a_thread_that_was_left_behind_is_used_again() {
        let (_temp, place) = rig(None);
        place.want().unwrap();
        let t3 = FakeT3::start(&place, serde_json::Value::Null);
        (t3.lock().unwrap().is_old, t3.lock().unwrap().has_no_lists, t3.lock().unwrap().lacks) = (true, true, vec!["thread.pin", "thread.pin.reorder"]);
        std::fs::write(place.t3_home.join("userdata/state.sqlite"), include_bytes!("../testdata/left.sqlite")).unwrap();
        let api = about(&place.t3_home).unwrap().0.speaking(true);
        let server = Server::of(&place.t3_home, &api);
        let read = |id: &str| server.read(id).map(|(status, answer)| (status, title_in(&answer), has_messages(&answer))).unwrap();
        assert_eq!([(404, None, true), (200, Some("My own".into()), false), (200, Some("Classroom".into()), true)], ["classroom-0", "classroom-1", "classroom-2"].map(read));
        let projects = server.projects().unwrap();
        assert!(has_project(&projects.1, "classroom-3") && is_without(&projects, "classroom-0") && is_without(&projects, "x"));
        assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
        assert_eq!(("classroom-3".to_owned(), vec!["open".to_owned()]), (place.room().unwrap().id, t3.lock().unwrap().done.clone()));
        assert!(place.folder(&place.room().unwrap()).is_dir());
    }

    /// As the real 0.0.22 is.
    #[cfg(unix)]
    #[test]
    fn a_t3_code_without_a_browser_gets_no_empty_chat() {
        let (_temp, place) = rig(None);
        place.want().unwrap();
        let t3 = FakeT3::start(&place, serde_json::Value::Null);
        (t3.lock().unwrap().is_old, t3.lock().unwrap().lacks) = (true, vec!["preview.list"]);
        let api = about(&place.t3_home).unwrap().0.speaking(true);
        assert_eq!(Err(NO_PANEL.into()), place.show_with(&api, URL));
        assert!(t3.lock().unwrap().done.is_empty() && !place.room().unwrap().is_begun);
        // Updated.
        t3.lock().unwrap().lacks.clear();
        assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
    }

    /// As the real 0.0.30 is. The helper would try for ever to pin it, with longer and longer pauses, and then be too late when it is deleted.
    #[test]
    fn where_nothing_can_be_pinned_our_thread_is_in_its_place() {
        let is_in_place = |thread: &str| Standing::of(&Json::parse(thread).unwrap()).is_in_place(&[]);
        assert!(is_in_place(r#"{"hasPins":false,"pinnedAt":null}"#));
        assert!(!is_in_place(r#"{"hasPins":true,"pinnedAt":null}"#) && !is_in_place(r#"{"pinnedAt":null}"#));
        assert!(!is_in_place(r#"{"hasPins":false,"archivedAt":"2026"}"#) && !is_in_place(r#"{"hasPins":false,"deletedAt":"2026"}"#));
        assert!(!is_in_place(r#"{"hasPins":false,"settledOverride":"settled"}"#));
    }

    /// As the real ones are up to 0.1.0, a moment before they are ready.
    #[test]
    fn a_question_that_is_never_answered_is_asked_again() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api = T3Api::at(listener.local_addr().unwrap(), "");
        std::thread::spawn(move || {
            let _too_early = listener.accept().unwrap();
            answer_as_t3(&listener, 1);
        });
        assert_eq!(200, api.first(ABOUT).unwrap().0);
    }

    /// As the real 0.0.39 and 0.0.30 are.
    #[cfg(unix)]
    #[test]
    fn what_an_even_older_t3_code_does_not_know_is_no_failure() {
        for lacks in [vec!["thread.auto-settle.set"], vec!["thread.auto-settle.set", "thread.pin", "thread.pin.reorder"]] {
            let (_temp, place) = rig(None);
            place.want().unwrap();
            let t3 = FakeT3::start(&place, serde_json::Value::Null);
            (t3.lock().unwrap().is_old, t3.lock().unwrap().lacks) = (true, lacks.clone());
            let api = about(&place.t3_home).unwrap().0.speaking(true);
            assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
            assert!(t3.lock().unwrap().has_tab && place.room().unwrap().is_made);
            // It put the thread away.
            t3.lock().unwrap().thread["settledOverride"] = "settled".into();
            assert_eq!(Ok(Shown::InList), place.show_with(&api, URL));
            assert_eq!("active", t3.lock().unwrap().thread["settledOverride"]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn nobody_hears_that_it_worked_if_it_did_not() {
        let (_temp, place) = rig(None);
        assert_eq!(None, place.why_silent(), "T3 Code is only closed");
        std::fs::write(place.t3_home.join("userdata/desktop-settings.json"), r#"{"wslOnly":true}"#).unwrap();
        assert!(place.place(URL).unwrap_err().contains("WSL"));
        std::fs::write(place.t3_home.join("userdata/desktop-settings.json"), r#"{"localEnvironmentEnabled":false}"#).unwrap();
        let why = place.place(URL).unwrap_err();
        assert!(why.contains("\"Local environment\" is off") && why.ends_with(MEANWHILE_NOWHERE), "{why}");
        // Its last server did not end properly.
        let runtime = place.t3_home.join("userdata/server-runtime.json");
        std::fs::write(&runtime, r#"{"port":1,"pid":1}"#).unwrap();
        assert_eq!(Some(LOCAL_OFF.into()), place.why_silent());
        std::fs::remove_file(place.t3_home.join("userdata/desktop-settings.json")).unwrap();
        assert_eq!(None, place.why_silent(), "that number belongs to somebody else now");
        std::fs::remove_file(runtime).unwrap();
        assert!(place.place(URL).unwrap().starts_with("Open T3 Code"));
        // It refuses.
        let t3 = FakeT3::start(&place, serde_json::Value::Null);
        t3.lock().unwrap().refuses = true;
        let why = place.place(URL).unwrap_err();
        assert!(why.contains("No.") && why.ends_with(MEANWHILE), "{why}");
        assert!(settings(&place).contains(ACTION) && place.theme_file().is_file() && place.room().is_some(), "all else stays usable");
        assert!(place.with_version(&why).ends_with("(T3 Code does not answer, so its version is not known)"), "it does not say its version");
        // Only its server is there.
        let listener = opened(&place.t3_home);
        std::thread::scope(|s| {
            s.spawn(move || answer_as_t3(&listener, 2));
            assert!(place.why_silent().unwrap().contains("not its desktop app"));
        });
        // Each reason only once, also in turns.
        let mut keeper = Keeper::default();
        let mut tell = |why: &str| keeper.tell_once(&place, Err(why.into())).is_err();
        assert_eq!([true, true, false, false], ["a", "b", "a", "b"].map(&mut tell));
        assert!((0..100).filter(|n| tell(&n.to_string())).count() < MOST_TOLD);
    }

    #[test]
    fn knows_which_versions_have_themes_with_css() {
        let known = ["0.0.45", "0.1.0", "0.1.9", "0.1.9-nightly.20261111.4515", "0.1.12", "0.2.0", "1.0.0", "", "new"].map(has_css);
        assert_eq!([false, false, false, false, true, true, true, true, true], known);
    }

    #[test]
    fn the_pauses_grow_but_not_for_ever() {
        let times = [0, AT_ONCE - 1, AT_ONCE, AT_ONCE + 1, AT_ONCE + 7, u32::MAX];
        assert_eq!([0, 0, 20, 40, 2560, 2560], times.map(|times| pause_after(times).as_secs()));
    }

    #[test]
    fn only_tabs_at_an_earlier_address_are_replaced() {
        let tab = |id: &str, url: &str| format!(r#"{{"tabId":"{id}","navStatus":{{"_tag":"Success","url":"{url}","title":""}}}}"#);
        let tabs = |list: &[String]| tabs_in(&format!(r#"{{"sessions":[{}]}}"#, list.join(",")), URL);
        assert_eq!((false, vec![]), tabs(&[]));
        assert_eq!((true, vec![]), tabs(&[tab("a", "http://127.0.0.1:48291/")]));
        assert_eq!((false, vec!["a".to_owned()]), tabs(&[tab("a", "http://127.0.0.1:48292/?k=x")]));
        let others = [tab("a", "http://127.0.0.1:3000/"), tab("b", "http://127.0.0.1:48300/"), tab("c", "https://example.com/"), r#"{"tabId":"d","navStatus":{"_tag":"Idle"}}"#.into()];
        assert_eq!((true, vec!["b".to_owned()]), tabs(&others));
        let ours = [tab("a", "http://127.0.0.1:48291/"), tab("b", "http://127.0.0.1:3000/"), tab("c", "http://127.0.0.1:48291.evil.example/")];
        let answer = format!(r#"{{"sessions":[{}]}}"#, ours.join(","));
        assert_eq!((3, vec!["a".to_owned()]), tabs_where(&answer, |port, _| Some(port) == port_of(URL)));
        assert_eq!((false, vec![]), tabs_in("nonsense", URL));
        let failed = |id: &str, url: &str| tab(id, url).replace("Success", "LoadFailed");
        let dead = [failed("a", "http://127.0.0.1:48291/"), failed("b", "http://127.0.0.1:3000/")];
        assert_eq!((false, vec!["a".to_owned()]), tabs(&dead[..1]));
        assert_eq!((true, vec!["a".to_owned()]), tabs(&dead));
    }

    #[test]
    fn settings_that_nobody_understands_do_not_keep_the_thread_away() {
        let (_temp, place) = rig(Some("{ // mine\n}"));
        let said = place.place(URL).unwrap();
        assert!(said.contains("Click \"Classroom\"") || said.starts_with("Open T3 Code"), "{said}");
        assert!(said.contains("Only the button") && said.contains("not valid JSON"), "{said}");
        assert_eq!("{ // mine\n}", settings(&place));
        assert!(place.room().is_some(), "the helper makes the thread");
    }

    #[test]
    fn a_thread_that_stays_away_is_told_even_if_nobody_can_be_asked() {
        let (_temp, place) = rig(None);
        place.place(URL).unwrap();
        let mut keeper = Keeper::default();
        let look = |keeper: &mut Keeper, result: Result<(), String>| {
            keeper.checked = None;
            keeper.look_for_it(&place, result)
        };
        assert_eq!((Ok(()), None), (look(&mut keeper, Ok(())), keeper.missing.clone()), "T3 Code is only closed");
        let file = place.t3_home.join("userdata/desktop-settings.json");
        std::fs::write(&file, r#"{"localEnvironmentEnabled":false}"#).unwrap();
        assert_eq!(Err(LOCAL_OFF.into()), look(&mut keeper, Ok(())));
        assert_eq!(None, keeper.missing(), "the computer can be slow");
        keeper.missing.as_mut().unwrap().1 = Instant::now().checked_sub(MAY_TAKE).unwrap();
        let _ = look(&mut keeper, Ok(()));
        assert_eq!(Some(LOCAL_OFF), keeper.missing());
        std::fs::remove_file(file).unwrap();
        assert_eq!((Ok(()), None), (look(&mut keeper, Ok(())), keeper.missing.clone()));
        // It runs and refuses. That was said before this look.
        std::fs::write(place.t3_home.join("userdata/server-runtime.json"), r#"{"port":1,"pid":1}"#).unwrap();
        keeper.problem = Some("No.".into());
        assert_eq!(Err("No.".into()), look(&mut keeper, Ok(())));
        place.remember(&Room { is_made: true, ..place.room().unwrap() }).unwrap();
        assert_eq!((Ok(()), None), (look(&mut keeper, Ok(())), keeper.missing.clone()));
        assert_eq!(None, keeper.problem, "it is there");
    }

    #[cfg(unix)]
    #[test]
    fn each_start_of_t3_code_is_another_chance() {
        let (_temp, place) = rig(None);
        let t3 = FakeT3::start(&place, serde_json::json!({ "deletedAt": "2026" }));
        // T3 Code did not want it so often that nothing was tried any more. Now it is another version.
        place.remember(&Room { id: "classroom-1".into(), is_begun: true, lost: MOST_LOST, ..Room::default() }).unwrap();
        t3.lock().unwrap().refused.push("\"classroom-1-thread.create\"".into());
        let mut keeper = Keeper::default();
        assert!(keeper.tend_at(&place, URL).unwrap_err().contains(REJECTED));
        assert_eq!(Ok(()), keeper.tend_at(&place, URL));
        assert!(place.room().is_some_and(|room| room.is_made && room.id != "classroom-1"));
        // Nobody has taken the plugin away, only its file is lost.
        std::fs::remove_file(place.room_file()).unwrap();
        assert_eq!((Ok(()), None), (Keeper::default().tend_at(&place, URL), place.room()), "it is not installed");
        plugin::install_for_test(&place.state_dir);
        let made = place.lost_room().unwrap();
        assert_eq!(Ok(()), Keeper::default().tend_at(&place, URL));
        assert_eq!(Some(made.id), place.room().map(|room| room.id), "its folder still says which one it is, so there are not two");
    }

    #[test]
    fn a_damaged_file_does_not_lose_our_thread() {
        let (_temp, place) = rig(None);
        std::fs::create_dir_all(place.state_dir.join("t3/classroom-1")).unwrap();
        assert_eq!(None, place.room(), "without the file, the thread is not ours any more");
        for text in ["", "{ half", "\0\0\0"] {
            std::fs::write(place.room_file(), text).unwrap();
            assert_eq!(Some(Room { id: "classroom-1".into(), is_begun: true, is_made: true, ..Room::default() }), place.room());
        }
        std::fs::create_dir(place.state_dir.join("t3/classroom-2")).unwrap();
        assert_eq!(None, place.room(), "which of them?");
    }

    /// A server that says who it is, and that there is no desktop app.
    fn answer_as_t3(listener: &std::net::TcpListener, times: usize) {
        use std::io::{Read, Write};
        for mut stream in listener.incoming().take(times).flatten() {
            let mut request = [0; 2048];
            let count = stream.read(&mut request).unwrap();
            let is_first = request[..count].starts_with(b"GET /.well-known");
            let body = if is_first { r#"{"environmentId":"e","orchestrationProtocolVersion":2}"# } else { r#"{"auth":{"bootstrapMethods":[]}}"# };
            write!(stream, "HTTP/1.0 200 OK\r\n\r\n{body}").unwrap();
        }
    }

    #[test]
    fn t3_code_may_need_a_moment_after_its_start() {
        let (_temp, place) = rig(None);
        place.place(URL).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        std::fs::write(place.t3_home.join("userdata/environment-id"), "e").unwrap();
        std::fs::write(place.t3_home.join("userdata/server-runtime.json"), format!(r#"{{"port":{port}}}"#)).unwrap();
        let mut keeper = Keeper::default();
        keeper.tend_at(&place, URL).unwrap();
        assert_eq!(None, keeper.seen, "it does not listen yet, so it is asked again");
        // Nor while an installation does this.
        let turn = place.take_turn().unwrap();
        keeper.failures = 0;
        keeper.tend_at(&place, URL).unwrap();
        assert_eq!(0, keeper.failures);
        drop(turn);
        let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        std::thread::scope(|s| {
            s.spawn(move || answer_as_t3(&listener, 2));
            keeper.tend_at(&place, URL).unwrap();
        });
        for _ in 0..MAX_SILENCE {
            assert_eq!(None, keeper.seen);
            keeper.tend_at(&place, URL).unwrap();
            if keeper.seen.is_some() {
                break;
            }
        }
        assert!(keeper.seen.is_some(), "but not so often for ever");
        assert!(keeper.was_open);
        for wait in [20, 40, 80, 160, 160] {
            keeper.leave_until = None;
            keeper.keep_tab_at(&place, URL).unwrap();
            let left = keeper.leave_until.unwrap() - Instant::now();
            assert!(keeper.was_open && left.as_secs().abs_diff(wait) <= 1, "{left:?}");
        }
    }

    /// Against a real T3 Code: plugin/t3/README.md says how.
    #[test]
    #[ignore = "needs a real T3 Code"]
    fn real() {
        let var = |name: &str| std::env::var(name).unwrap();
        let place = Place { t3_home: var("REAL_T3_HOME").into(), state_dir: var("REAL_STATE").into() };
        match var("REAL_DO").as_str() {
            "place" => println!("{:?}", place.place(&var("REAL_URL"))),
            "unplace" => println!("{:?}", place.unplace()),
            "uncover" => {
                let thread = var("REAL_THREAD");
                let mut tabs = Tabs::default();
                let found = tabs.covers_at(&place, &var("REAL_URL"), &thread);
                println!("{:?}", found.and_then(|found| tabs.uncover_at(&place, &thread, &found)));
            }
            _ => {
                let (mut keeper, start) = (Keeper::default(), std::time::Instant::now());
                while start.elapsed() < Duration::from_secs(var("REAL_SECONDS").parse().unwrap()) {
                    let seen = keeper.seen;
                    let guard = |keeper: &mut Keeper| keeper.guard_at(&place, &var("REAL_URL"), |id| t3_threads::look_closely(&place.t3_home, id));
                    let result = keeper.tend_at(&place, &var("REAL_URL")).and_then(|()| guard(&mut keeper));
                    if keeper.seen != seen || result.is_err() {
                        println!("{:.1} s: {result:?}", start.elapsed().as_secs_f32());
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }
}
