//! What only T3 Code's own database tells about a session: which thread started it, and whether its thread is settled or
//! archived. T3 Code tells nobody when that changes, so the watcher looks, but only after the database has changed.

use crate::files::{is_settled, write_file_quickly};
use crate::fingerprint;
use crate::sqlite::{Database, Value};
use classroom_core::{Aside, time, SessionReport, SessionStore};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const TABLE: &str = "orchestration_v2_projection_threads";
/// Before version 0.1, with protocol 1, T3 Code had another database, and what is in `payload_json` now were columns.
const OLD_TABLE: &str = "projection_threads";
/// What we need of these columns, with the names that `payload_json` has for it.
const OLD_COLUMNS: [(&str, &str); 8] = [("thread_id", "id"), ("title", "title"), ("deleted_at", "deletedAt"), ("archived_at", "archivedAt"),
    ("settled_override", "settledOverride"), ("snoozed_until", "snoozedUntil"), ("pinned_at", "pinnedAt"), ("pin_order_key", "pinOrderKey")];
/// Only since about version 0.1.12. Of all threads that are not archived or deleted, with what T3 Code's list needs of them.
const LISTED: &str = "orchestration_v2_projection_threads_active_shell_idx";

/// A thread, as T3 Code knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thread {
    pub title: String,
    /// The thread whose agent this one is.
    pub parent: Option<String>,
    /// Settled, archived or deleted: it is in none of the usual lists.
    pub is_away: bool,
    /// Archived or deleted, which is more than settled.
    pub is_archived: bool,
    /// T3 Code would show an empty page instead of it.
    pub is_deleted: bool,
}

/// An update leaves the old one there, and whoever goes back to an old version has the new one there. So it is the one that was written last.
fn database_in(t3_home: &Path) -> PathBuf {
    let [new, old] = ["statev2.sqlite", "state.sqlite"].map(|name| t3_home.join("userdata").join(name));
    let written = |path: &Path| dates_of(path).into_iter().max().flatten();
    if written(&old) > written(&new) { old } else { new }
}

/// Of the database and its log.
fn dates_of(database: &Path) -> Marks {
    [database, &database.with_extension("sqlite-wal")].map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok()).into()
}

/// From a version before 0.1, as JSON with the names that later ones use.
fn old_thread_in(database: &Database, id: &str) -> Option<serde_json::Value> {
    let row = database.row(OLD_TABLE, id)?;
    let value = |wanted: &str| match row.iter().find(|(column, _)| column == wanted) {
        Some((_, Value::Text(text))) => text.as_str().into(),
        _ => serde_json::Value::Null,
    };
    let mut thread: serde_json::Map<_, _> = OLD_COLUMNS.iter().map(|(column, name)| ((*name).to_owned(), value(column))).collect();
    thread.insert(HAS_PINS.into(), row.iter().any(|(column, _)| column == "pinned_at").into());
    Some(thread.into())
}

/// Before 0.0.36, T3 Code could not pin. False then, and missing or true otherwise.
pub const HAS_PINS: &str = "hasPins";

/// What T3 Code says about a thread and its projects since 0.0.29, for one that cannot be asked yet: status and answer. None: its database cannot be read.
pub fn old_answers(t3_home: &Path, id: &str) -> Option<(u16, String)> {
    let database = Database::open(&database_in(t3_home))?;
    let Some(mut thread) = old_thread_in(&database, id).filter(|thread| thread["deletedAt"].is_null()) else {
        database.each(OLD_TABLE, ["thread_id"], &mut |_| {})?;
        return Some((404, "thread_not_found".into()));
    };
    let is_used = database.row(OLD_TABLE, id)?.iter().any(|(column, value)| ["latest_turn_id", "latest_user_message_at"].contains(&&**column) && *value != Value::Null);
    (thread["messages"], thread["latestTurn"]) = (if is_used { serde_json::json!([{}]) } else { serde_json::json!([]) }, serde_json::Value::Null);
    Some((200, serde_json::json!({ "thread": thread }).to_string()))
}

pub fn old_projects(t3_home: &Path) -> Option<(u16, String)> {
    let mut all = Vec::new();
    Database::open(&database_in(t3_home))?.each("projection_projects", ["project_id", "deleted_at"], &mut |[id, deleted]| {
        if let (Value::Text(id), Value::Null) = (id, deleted) {
            all.push(serde_json::json!({ "id": id }));
        }
    })?;
    Some((200, serde_json::json!({ "projects": all }).to_string()))
}

fn thread_in(database: &Database, id: &str) -> Option<Thread> {
    let Some(row) = database.row(TABLE, id) else {
        let old = old_thread_in(database, id)?;
        let has = |name: &str| old[name].is_string();
        let is_archived = has("archivedAt") || has("deletedAt");
        // An agent had no thread of its own then.
        return Some(Thread { title: old["title"].as_str().unwrap_or_default().into(), parent: None, is_deleted: has("deletedAt"), is_archived,
            is_away: is_archived || old["settledOverride"] == "settled" });
    };
    let get = |name: &str| row.iter().find(|(column, _)| column == name).map(|(_, value)| value);
    let text = |name: &str| if let Some(Value::Text(text)) = get(name) { text.as_str() } else { "" };
    let more: serde_json::Value = serde_json::from_str(text("payload_json")).ok()?;
    let lineage = &more["lineage"];
    let is_agent = lineage["relationshipToParent"] == "subagent" || lineage["workflowStep"] == true;
    let is_archived = !text("archived_at").is_empty() || !text("deleted_at").is_empty();
    Some(Thread {
        title: text("title").into(),
        parent: lineage["parentThreadId"].as_str().filter(|_| is_agent || id.starts_with(Aside::THREAD)).map(str::to_owned),
        is_deleted: !text("deleted_at").is_empty(),
        is_away: is_archived || more["settledOverride"] == "settled",
        is_archived,
    })
}

pub fn look_up(t3_home: &Path, id: &str) -> Option<Thread> {
    thread_in(&Database::open(&database_in(t3_home))?, id)
}

/// All that T3 Code knows about a thread, as JSON, and the places of the other pinned threads in its list, where the smallest is the first.
pub fn look_closely(t3_home: &Path, id: &str) -> Option<(String, Vec<String>)> {
    let database = Database::open(&database_in(t3_home))?;
    let thread = match database.row(TABLE, id) {
        Some(row) => match row.into_iter().find(|(column, _)| column == "payload_json") {
            Some((_, Value::Text(thread))) => thread,
            _ => return None,
        },
        None => old_thread_in(&database, id)?.to_string(),
    };
    // If this cannot be read, only the order is not known.
    let listed = listed(&database).unwrap_or_default();
    let place = |entry: [Value; 3]| match entry {
        [Value::Text(other), Value::Text(_), Value::Text(place)] if other != id => Some(place),
        _ => None,
    };
    Some((thread, listed.into_iter().filter_map(place).collect()))
}

/// Of all threads in T3 Code's list: the id, since when it is pinned, and its place. Without the index, at least of those that are pinned.
fn listed(database: &Database) -> Option<Vec<[Value; 3]>> {
    if let Some(all) = database.entries(LISTED, ["thread_id", "'$.pinnedAt'", "'$.pinOrderKey'"]) {
        return Some(all);
    }
    let mut all = Vec::new();
    let mut pick = |[id, archived, deleted, payload]: [Value; 4]| {
        let Value::Text(payload) = payload else { return };
        // Most are not pinned, and to look for that costs much less than to read them.
        if archived != Value::Null || deleted != Value::Null || !payload.contains("\"pinnedAt\":\"") {
            return;
        }
        let Ok(thread) = serde_json::from_str::<serde_json::Value>(&payload) else { return };
        let text = |name: &str| thread[name].as_str().map_or(Value::Null, |text| Value::Text(text.into()));
        all.push([id, text("pinnedAt"), text("pinOrderKey")]);
    };
    if database.each(TABLE, ["thread_id", "archived_at", "deleted_at", "payload_json"], &mut pick).is_some() {
        return Some(all);
    }
    all.clear();
    let mut pick = |[id, archived, deleted, pinned, place]: [Value; 5]| {
        if (&archived, &deleted) == (&Value::Null, &Value::Null) && pinned != Value::Null {
            all.push([id, pinned, place]);
        }
    };
    if database.each(OLD_TABLE, ["thread_id", "archived_at", "deleted_at", "pinned_at", "pin_order_key"], &mut pick).is_none() {
        // It has no pins yet.
        database.each(OLD_TABLE, ["thread_id"], &mut |_| {})?;
    }
    Some(all)
}

/// The thread in which this session of Claude Code runs. Until about version 0.1.9, T3 Code did not tell that to Claude.
pub fn of_session(t3_home: &Path, session: &str) -> Option<String> {
    if session.is_empty() {
        return None;
    }
    let database = Database::open(&database_in(t3_home))?;
    let mut found = None;
    let mut look = |[thread, about]: [Value; 2]| {
        let (Value::Text(thread), Value::Text(about)) = (thread, about) else { return };
        if !about.contains(session) {
            return;
        }
        let Ok(about) = serde_json::from_str::<serde_json::Value>(&about) else { return };
        if [&about["nativeThreadRef"]["nativeId"], &about["resume"], &about["sessionId"]].iter().any(|id| *id == session) {
            found = Some(thread);
        }
    };
    if database.each("orchestration_v2_projection_provider_threads", ["thread_id", "payload_json"], &mut look).is_none() {
        database.each("provider_session_runtime", ["thread_id", "resume_cursor_json"], &mut look)?;
    }
    found
}

/// The ids and titles of all threads that are not deleted and whose id begins like this.
pub fn beginning_with(t3_home: &Path, start: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut pick = |[id, deleted, title]: [Value; 3]| match (id, deleted, title) {
        (Value::Text(id), Value::Null, Value::Text(title)) if id.starts_with(start) => found.push((id, title)),
        _ => {}
    };
    if let Some(database) = Database::open(&database_in(t3_home)) {
        let _ = [TABLE, OLD_TABLE].iter().any(|table| database.each(table, ["thread_id", "deleted_at", "title"], &mut pick).is_some());
    }
    found
}

/// T3 Code removes what it had about a deleted thread some time later. False if its database cannot be read as we know it.
pub fn is_gone(t3_home: &Path, id: &str) -> bool {
    let Some(database) = Database::open(&database_in(t3_home)) else { return false };
    database.row(TABLE, id).is_none() && database.row(OLD_TABLE, id).is_none() && listed(&database).is_some()
}

/// Something else after each change of the database.
pub fn changes(t3_home: &Path) -> Marks {
    dates_of(&database_in(t3_home))
}

/// A session whose thread is watched.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Followed {
    pub session_id: String,
    /// Where the reporter's settings for it are.
    pub installed_in: String,
    pub t3_home: PathBuf,
    pub thread: String,
    /// What the app was told.
    pub is_away: bool,
    pub is_archived: bool,
    /// The name of the chat. None: the person does not want texts to be sent.
    pub title: Option<String>,
}

/// As long as finished sessions rest in the app.
const KEEP: Duration = Duration::from_millis(SessionStore::REST_FOR.unsigned_abs());
const RETRY: Duration = Duration::from_secs(20);

fn folder_in(watched: &Path) -> PathBuf {
    watched.join("threads")
}

/// Remembers a session at each of its turns. `watched` is the folder of this computer's session files.
pub fn follow(watched: &Path, new: Followed) -> io::Result<()> {
    let folder = folder_in(watched);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(fingerprint::of(&new.session_id, 12) + ".json");
    let old = read(&path).filter(|old| old.thread == new.thread).unwrap_or_default();
    let (is_away, is_archived) = (new.is_away || old.is_away, new.is_archived || old.is_archived);
    write_file_quickly(&path, &serde_json::to_string(&Followed { is_away, is_archived, title: new.title.clone().or(old.title), ..new })?, true)
}

/// We have settled its thread ourselves. So it is news at once if the person takes that back.
pub fn settled(watched: &Path, session_id: &str) {
    let path = folder_in(watched).join(fingerprint::of(session_id, 12) + ".json");
    // Not before its database says so, or the next look would bring it back.
    if let Some(known) = read(&path).filter(|known| !known.is_away && look_up(&known.t3_home, &known.thread).is_some_and(|thread| thread.is_away)) {
        let _ = write_file_quickly(&path, &serde_json::to_string(&Followed { is_away: true, ..known }).unwrap_or_default(), true);
    }
}

fn read(path: &Path) -> Option<Followed> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// When the database and the sessions in a folder have last changed.
pub type Marks = Vec<Option<SystemTime>>;

#[derive(Default)]
pub struct Threads {
    folder: PathBuf,
    seen: RefCell<BTreeMap<PathBuf, Marks>>,
    /// The sessions, with the dates of their files: these are read again only after they have changed.
    known: RefCell<HashMap<PathBuf, (SystemTime, Followed)>>,
    /// The app did not take the news.
    failed: RefCell<Option<Instant>>,
}

impl Threads {
    pub fn new(watched: &Path) -> Self {
        Threads { folder: folder_in(watched), ..Default::default() }
    }

    /// All that are watched.
    pub fn all(&self) -> Vec<Followed> {
        let files = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        files.filter_map(|file| self.read(&file.path(), file.metadata().and_then(|m| m.modified()).ok())).collect()
    }

    fn read(&self, path: &Path, changed: Option<SystemTime>) -> Option<Followed> {
        if let Some((_, followed)) = self.known.borrow().get(path).filter(|(at, _)| Some(*at) == changed) {
            return Some(followed.clone());
        }
        let followed = read(path)?;
        if let Some(at) = changed.filter(|at| is_settled(*at)) {
            self.known.borrow_mut().insert(path.into(), (at, followed.clone()));
        }
        Some(followed)
    }

    /// Tells the app who was settled, archived or brought back. `send` returns whether the app took it.
    /// Returns false if there is nobody to watch.
    pub fn tend(&self, mut send: impl FnMut(&SessionReport, &str) -> bool) -> bool {
        let mut homes: BTreeMap<PathBuf, Vec<(PathBuf, Followed)>> = BTreeMap::new();
        // Hundreds of sessions share a few folders.
        let mut places: BTreeMap<(PathBuf, String), bool> = BTreeMap::new();
        for file in std::fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = file.path();
            if !path.extension().is_some_and(|e| e == "json") {
                continue;
            }
            // T3 Code or the reporter was removed.
            let is_there = |f: &Followed| f.t3_home.exists() && !crate::reporter_config::ReporterConfig::is_removed_from(&f.installed_in);
            let changed = file.metadata().and_then(|m| m.modified()).ok();
            let mut is_used = |f: &Followed| *places.entry((f.t3_home.clone(), f.installed_in.clone())).or_insert_with(|| is_there(f));
            let known = self.read(&path, changed).filter(|f| is_used(f));
            let is_old = changed.is_some_and(|at| at.elapsed().is_ok_and(|age| age > KEEP));
            match known.filter(|_| !is_old) {
                Some(known) => homes.entry(known.t3_home.clone()).or_default().push((path, known)),
                None => {
                    self.known.borrow_mut().remove(&path);
                    drop(std::fs::remove_file(path));
                }
            }
        }
        let any = !homes.is_empty();
        if self.failed.borrow().is_some_and(|at| at.elapsed() < RETRY) {
            return any;
        }
        for (home, sessions) in homes {
            let database = database_in(&home);
            let mut marks = changes(&home);
            marks.push(std::fs::metadata(&self.folder).and_then(|m| m.modified()).ok());
            if self.seen.borrow().get(&home) == Some(&marks) {
                continue;
            }
            let Some(open) = Database::open(&database) else { continue };
            let mut complete = true;
            for (path, known) in sessions {
                let Some(thread) = thread_in(&open, &known.thread) else { continue };
                let is_same = (thread.is_away, thread.is_archived) == (known.is_away, known.is_archived);
                let title = known.title.is_some().then_some(thread.title);
                if is_same && title == known.title {
                    continue;
                }
                // An app that does not know this field yet ignores the report, because of `if_working`.
                let news = SessionReport {
                    sent_at: time::now(), machine: crate::process::machine_name(), session_id: known.session_id.clone(), hidden: (!is_same).then_some(thread.is_away), archived: thread.is_archived,
                    t3_title: title.clone().filter(|_| title != known.title), if_working: true, ..Default::default()
                };
                if send(&news, &known.installed_in) {
                    self.known.borrow_mut().remove(&path); // It keeps its date.
                    // Its age counts from its last turn.
                    let age = std::fs::metadata(&path).and_then(|m| m.modified());
                    let text = serde_json::to_string(&Followed { is_away: thread.is_away, is_archived: thread.is_archived, title, ..known }).unwrap_or_default();
                    if let (Ok(()), Ok(age)) = (write_file_quickly(&path, &text, true), age) {
                        let _ = std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(age));
                    }
                } else {
                    complete = false;
                }
            }
            *self.failed.borrow_mut() = (!complete).then(Instant::now);
            if complete {
                self.seen.borrow_mut().insert(home, marks);
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn rig() -> (TempDir, PathBuf) {
        let dir = TempDir::new();
        let home = PathBuf::from(dir.path("t3"));
        std::fs::create_dir_all(home.join("userdata")).unwrap();
        std::fs::write(database_in(&home), include_bytes!("../testdata/threads.sqlite")).unwrap();
        (dir, home)
    }

    #[test]
    fn knows_parents_and_who_is_away() {
        let (_dir, home) = rig();
        let get = |id: &str| look_up(&home, id);
        assert_eq!(Some(Thread { title: "Title 2".into(), parent: Some("thread:1".into()), ..Thread::default() }), get("thread:2"));
        assert_eq!((None, false), get("thread:3").map(|t| (t.parent, t.is_away)).unwrap(), "a fork works for itself");
        assert_eq!(None, get("thread:99"));
        assert!(!get("thread:7").unwrap().is_away);
        std::fs::write(home.join("userdata/statev2.sqlite-wal"), include_bytes!("../testdata/threads.sqlite-wal")).unwrap();
        assert!(get("thread:7").unwrap().is_away, "archived");
        assert!(get("thread:8").unwrap().is_away, "settled");
        assert!(!get("thread:7").unwrap().is_deleted, "it can still be opened");
        assert_eq!(None, look_up(Path::new("/nowhere"), "thread:1"));
    }

    #[test]
    fn a_side_chat_of_ours_belongs_to_the_one_who_was_asked() {
        let (_dir, home) = rig();
        std::fs::write(database_in(&home), include_bytes!("../testdata/side.sqlite")).unwrap();
        let parent = |id: &str| look_up(&home, id).unwrap().parent;
        let parents = ["classroom-btw-classroom-0a1b", "thread:1", "thread:3"].map(parent);
        assert_eq!([Some("thread:1".into()), None, None], parents, "one of the person works for itself");
    }

    #[test]
    fn a_deleted_thread_is_only_gone_where_the_database_says_so() {
        let (_dir, home) = rig();
        assert!(is_gone(&home, "thread:99") && !is_gone(&home, "thread:1"), "also without the index");
        std::fs::write(database_in(&home), include_bytes!("../testdata/pins.sqlite")).unwrap();
        assert!(is_gone(&home, "thread:99") && !is_gone(&home, "thread:1"));
        std::fs::write(database_in(&home), "nonsense").unwrap();
        assert!(!is_gone(&home, "thread:99") && !is_gone(Path::new("/nowhere"), "thread:1"));
    }

    #[test]
    fn who_was_settled_here_is_news_only_when_it_is_brought_back() {
        let (dir, home) = rig();
        let watched = PathBuf::from(dir.path("watched"));
        std::fs::write(crate::reporter_config::ReporterConfig::path_in(&dir.path("")), "{}").unwrap();
        let (session_id, thread) = ("s".into(), "thread:8".into());
        let known = Followed { session_id, thread, installed_in: dir.path(""), t3_home: home.clone(), ..Followed::default() };
        follow(&watched, known).unwrap();
        let is_away = || Threads::new(&watched).all()[0].is_away;
        settled(&watched, "s");
        settled(&watched, "nobody");
        assert!(!is_away(), "the database does not say so yet");
        std::fs::write(home.join("userdata/statev2.sqlite-wal"), include_bytes!("../testdata/threads.sqlite-wal")).unwrap();
        settled(&watched, "s");
        assert!(is_away());
        let threads = Threads::new(&watched);
        threads.tend(|_, _| panic!("they know"));
        std::fs::remove_file(home.join("userdata/statev2.sqlite-wal")).unwrap();
        let mut back = 0;
        threads.tend(|r, _| {
            back += i32::from(r.hidden == Some(false));
            true
        });
        assert_eq!(1, back);
    }

    #[test]
    fn knows_the_order_of_the_pinned_ones() {
        let (_dir, home) = rig();
        // This T3 Code has no such index.
        assert!(look_closely(&home, "thread:1").is_some_and(|(thread, others)| thread.starts_with('{') && others.is_empty()));
        std::fs::write(database_in(&home), include_bytes!("../testdata/pins.sqlite")).unwrap();
        let get = |id: &str| {
            let (thread, mut others) = look_closely(&home, id).unwrap();
            others.sort();
            (serde_json::from_str::<serde_json::Value>(&thread).unwrap()["id"].as_str().unwrap().to_owned(), others.join(" "))
        };
        assert_eq!(("thread:1".into(), "h n t".into()), get("thread:1"), "neither the archived nor the deleted one, nor the one without a place");
        assert_eq!(("thread:20".into(), "n t".into()), get("thread:20"));
        assert_eq!(("thread:50".into(), "h n t".into()), get("thread:50"), "although it is archived");
        assert_eq!(None, look_closely(&home, "thread:99"));
    }

    #[test]
    fn reads_the_databases_of_older_versions() {
        let (_dir, home) = rig();
        let order = |id: &str| look_closely(&home, id).map(|(_, mut others)| {
            others.sort();
            others.join(" ")
        });
        // 0.1.0 to 0.1.9: without the index.
        std::fs::write(database_in(&home), include_bytes!("../testdata/unlisted.sqlite")).unwrap();
        assert_eq!([Some("h".into()), Some("h n".into()), None], ["thread:1", "thread:3", "thread:99"].map(order), "neither the archived nor the deleted one");
        assert!(is_gone(&home, "thread:99") && !is_gone(&home, "thread:5"));
        let session = |n: u32| of_session(&home, &format!("0b7c1a52-0000-4000-8000-00000000000{n}"));
        assert_eq!((None, Some("thread:2".into())), (session(1), session(2)));
        // 0.0.45: another file, another table, and columns instead of JSON.
        std::fs::remove_file(database_in(&home)).unwrap();
        std::fs::write(home.join("userdata/state.sqlite"), include_bytes!("../testdata/old.sqlite")).unwrap();
        assert_eq!([Some("h".into()), Some("h n".into()), None], ["thread:1", "thread:3", "thread:99"].map(order));
        assert!(is_gone(&home, "thread:99") && !is_gone(&home, "thread:5"));
        assert_eq!(vec![("thread:19".to_owned(), "Title 19".to_owned())], beginning_with(&home, "thread:19"));
        assert!(beginning_with(&home, "thread:5").is_empty(), "it is deleted");
        let away = ["thread:1", "thread:3", "thread:4", "thread:5"].map(|id| look_up(&home, id).map(|t| (t.is_away, t.is_archived, t.is_deleted)).unwrap());
        assert_eq!([(false, false, false), (true, false, false), (true, true, false), (true, true, true)], away);
        assert_eq!("Title 3", look_up(&home, "thread:3").unwrap().title);
        let one: serde_json::Value = serde_json::from_str(&look_closely(&home, "thread:1").unwrap().0).unwrap();
        assert_eq!(serde_json::json!(["2026", "n", null, null]), serde_json::json!([one["pinnedAt"], one["pinOrderKey"], one["deletedAt"], one["archivedAt"]]));
        assert_eq!((Some("thread:3".into()), None, None), (session(1), session(2), of_session(&home, "")));
        assert_ne!(vec![None, None], changes(&home));
        // After an update, the old file stays, and nothing in it counts any more.
        std::fs::write(home.join("userdata/statev2.sqlite"), include_bytes!("../testdata/unlisted.sqlite")).unwrap();
        let written = |name: &str, at: u64| std::fs::File::options().write(true).open(home.join("userdata").join(name)).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at));
        written("state.sqlite", 1000).unwrap();
        assert_eq!(None, session(1));
        // Unless the person has gone back to the old version.
        written("statev2.sqlite", 999).unwrap();
        assert_eq!(Some("thread:3".into()), session(1));
    }

    #[test]
    fn tells_the_app_once() {
        let (dir, home) = rig();
        let watched = PathBuf::from(dir.path("watched"));
        std::fs::write(crate::reporter_config::ReporterConfig::path_in(&dir.path("")), "{}").unwrap();
        let threads = Threads::new(&watched);
        assert!(!threads.tend(|_, _| panic!()));
        let add = |n: i32| follow(&watched, Followed { session_id: format!("s{n}"), installed_in: dir.path(""), t3_home: home.clone(), thread: format!("thread:{n}"), is_away: false, is_archived: false, title: None }).unwrap();
        for n in [1, 7, 8] {
            add(n);
        }
        assert!(threads.tend(|_, _| panic!("nothing has changed")));
        std::fs::write(home.join("userdata/statev2.sqlite-wal"), include_bytes!("../testdata/threads.sqlite-wal")).unwrap();
        threads.tend(|_, _| false);
        let mut told = Vec::new();
        threads.tend(|_, _| panic!("not again at once"));
        *threads.failed.borrow_mut() = None;
        threads.tend(|r, _| {
            told.push((r.session_id.clone(), r.hidden));
            true
        });
        told.sort();
        assert_eq!(vec![("s7".into(), Some(true)), ("s8".into(), Some(true))], told);
        threads.tend(|_, _| panic!("they know"));
        // Its next turn does not forget that.
        add(7);
        assert!(threads.tend(|_, _| panic!("they still know")));
        std::fs::remove_file(home.join("userdata/statev2.sqlite-wal")).unwrap();
        let mut back = 0;
        threads.tend(|r, _| {
            back += i32::from(r.hidden == Some(false));
            true
        });
        assert_eq!(2, back);
    }
}
