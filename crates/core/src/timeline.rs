use crate::{json, time, Session, SessionStatus, Time, HOUR, MINUTE, SECOND};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// What matters in the timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpanKind {
    #[default]
    Open,
    Working,
    Waiting,
}

/// A stretch of time in which a session did the same thing.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub key: Arc<str>,
    pub kind: SpanKind,
    pub from: Time,
    pub to: Time,
}

/// How long a session worked and waited for the person, in milliseconds. It outlives the session itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub key: Arc<str>,
    pub name: Arc<str>,
    pub worked: i64,
    pub waited: i64,
}

/// For people: "45 s", "12 min", "1 h 5 min".
pub fn duration(ms: i64) -> String {
    let minutes = ms / MINUTE;
    match (minutes / 60, minutes % 60) {
        (0, 0) => format!("{} s", ms / SECOND),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// `names` gives project and account for each key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedTimeline {
    pub spans: Vec<Span>,
    pub names: BTreeMap<String, [String; 2]>,
}

/// Remembers who worked and who waited in the last hours. Not thread-safe: the window looks at it by itself.
pub struct Timeline {
    spans: Vec<Span>,
    names: HashMap<Arc<str>, Name>,
    cleaned: Time,
}

struct Name {
    project: Arc<str>,
    account: Arc<str>,
    /// Where in the list the latest span of the session is.
    last: Option<usize>,
}

/// A longer silence means that the app was off or this computer slept, and nobody knows what happened.
const MAX_GAP: i64 = 90 * SECOND;
const MAX_SPANS: usize = 20_000;

/// A span in the file.
#[derive(Serialize, Deserialize)]
struct SavedSpan<K> {
    key: K,
    #[serde(default)]
    kind: SpanKind,
    #[serde(default = "time::never", with = "time::iso")]
    from: Time,
    #[serde(default = "time::never", with = "time::iso")]
    to: Time,
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Timeline {
    pub const KEEP: i64 = 24 * HOUR;

    pub fn new() -> Self {
        Timeline { spans: Vec::new(), names: HashMap::new(), cleaned: time::MIN }
    }

    fn kind_of(s: &Session, now: Time) -> Option<SpanKind> {
        match s.status_at(now) {
            SessionStatus::Working => Some(SpanKind::Working),
            SessionStatus::NeedsYou | SessionStatus::Failed => Some(SpanKind::Waiting),
            SessionStatus::Gone => None,
            _ => Some(SpanKind::Open),
        }
    }

    /// Call this after every change, and at least once per minute.
    pub fn note<'a>(&mut self, sessions: impl IntoIterator<Item = &'a Arc<Session>>, now: Time) {
        for s in sessions {
            let Some(kind) = Self::kind_of(s, now) else { continue };
            self.add_name(s.key(), s.name(), &s.account_name);
            let Some(key) = self.names.get_key_value(s.key()).map(|(key, _)| key.clone()) else { continue };
            let Some(name) = self.names.get_mut(&key) else { continue };
            if *name.project != *s.name() {
                name.project = s.name().into();
            }
            if *name.account != *s.account_name {
                name.account = s.account_name.as_str().into();
            }
            if let Some(before) = name.last.and_then(|at| self.spans.get_mut(at)) {
                if now >= before.to && now - before.to < MAX_GAP {
                    before.to = now;
                    if before.kind == kind {
                        continue;
                    }
                }
            }
            name.last = Some(self.spans.len());
            self.spans.push(Span { key, kind, from: now, to: now });
        }
        if (now - self.cleaned).abs() < 5 * MINUTE && self.spans.len() <= MAX_SPANS {
            return;
        }
        self.cleaned = now;
        let mut spans = std::mem::take(&mut self.spans);
        spans.retain(|s| now - s.to < Self::KEEP && s.from <= now);
        self.keep(spans, MAX_SPANS * 9 / 10);
    }

    /// Goes on with the last ones of these.
    fn keep(&mut self, mut spans: Vec<Span>, max: usize) {
        spans.drain(..spans.len().saturating_sub(max));
        spans.shrink_to(spans.len() + 64);
        self.names.values_mut().for_each(|name| name.last = None);
        for (i, span) in spans.iter().enumerate() {
            if let Some(name) = self.names.get_mut(&span.key) {
                name.last = Some(i);
            }
        }
        self.names.retain(|_, name| name.last.is_some());
        self.spans = spans;
    }

    /// Everybody who worked or waited since then. Who worked longest comes first.
    pub fn shares(&self, since: Time) -> Vec<Share> {
        let mut all: Vec<Share> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        for span in self.spans.iter().filter(|s| s.to > since && s.kind != SpanKind::Open) {
            let Some(name) = self.names.get(&span.key) else { continue };
            let place = *places.entry(&span.key).or_insert(all.len());
            if place == all.len() {
                all.push(Share { key: span.key.clone(), name: name.project.clone(), worked: 0, waited: 0 });
            }
            let time = span.to - span.from.max(since);
            match (all.get_mut(place), span.kind) {
                (Some(share), SpanKind::Waiting) => share.waited += time,
                (Some(share), _) => share.worked += time,
                (None, _) => {}
            }
        }
        // Less than a second is nothing to show.
        all.retain(|s| s.worked.max(s.waited) >= SECOND);
        all.sort_by(|a, b| (b.worked, b.waited, &a.key).cmp(&(a.worked, a.waited, &b.key)));
        all
    }

    /// All work of the last day, and the time in which any Claude worked.
    pub fn together(&self, now: Time) -> (i64, i64) {
        let since = now - Self::KEEP;
        let mut work: Vec<(Time, Time)> = self.spans.iter().filter(|s| s.kind == SpanKind::Working && s.to > since).map(|s| (s.from.max(since), s.to)).collect();
        work.sort_unstable();
        let (mut worked, mut passed, mut end) = (0, 0, since);
        for (from, to) in work {
            worked += to - from;
            passed += (to - from.max(end)).max(0);
            end = end.max(to);
        }
        (worked, passed)
    }

    /// How much more got done in the last day because Claudes worked side by side: all their work, against the time in which any of them worked.
    /// Only measured, never made up. It is there to cheer: no number that is no gain, such as 1X, and no reproach.
    pub fn cheer(&self, now: Time) -> String {
        let (worked, passed) = self.together(now);
        if passed < MINUTE {
            return "A fresh start! Give a Claude a task, and watch your number grow.".into();
        }
        // In tenths, so that both numbers say the same.
        let tenths = (worked * 10 + passed / 2) / passed;
        if tenths < 12 {
            return format!("Your Claudes worked {} for you in the last day. Let two work at once, and you get 2X!", duration(worked));
        }
        let times = if tenths % 10 == 0 { (tenths / 10).to_string() } else { format!("{}.{}", tenths / 10, tenths % 10) };
        format!("You were {times}X as productive in the last day! Your Claudes did {} of work in only {}. That is +{}%.", duration(worked), duration(passed), tenths * 10 - 100)
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    pub fn save(&self) -> String {
        #[derive(Serialize)]
        struct Saving<'a> {
            spans: Vec<SavedSpan<&'a str>>,
            names: BTreeMap<&'a str, [&'a str; 2]>,
        }
        let saving = Saving {
            spans: self.spans.iter().map(|s| SavedSpan { key: &*s.key, kind: s.kind, from: s.from, to: s.to }).collect(),
            names: self.names.iter().map(|(key, name)| (&**key, [&*name.project, &*name.account])).collect(),
        };
        serde_json::to_string(&saving).unwrap_or_default()
    }

    /// Unreadable data is ignored.
    pub fn load(&mut self, json: &str, now: Time) {
        #[derive(Deserialize)]
        struct Loading {
            #[serde(deserialize_with = "json::known")]
            spans: Vec<SavedSpan<Option<String>>>,
            names: BTreeMap<String, Option<Vec<Option<String>>>>,
        }
        let Ok(saved) = serde_json::from_str::<Loading>(json.trim_start_matches('\u{feff}')) else { return };
        for (key, name) in saved.names {
            if let Some([Some(project), Some(account)]) = name.as_deref() {
                self.add_name(&key, project, account);
            }
        }
        // All spans of a session share its key.
        let key = |key: Option<String>| Some(self.names.get_key_value(key?.as_str())?.0.clone());
        let spans = saved.spans.into_iter().filter_map(|s| Some(Span { key: key(s.key)?, kind: s.kind, from: s.from, to: s.to })).collect();
        self.add(spans, now);
    }

    /// Like `load`, without a file.
    pub fn load_saved(&mut self, saved: SavedTimeline, now: Time) {
        for (key, [project, account]) in &saved.names {
            self.add_name(key, project, account);
        }
        self.add(saved.spans, now);
    }

    fn add_name(&mut self, key: &str, project: &str, account: &str) {
        if !self.names.contains_key(key) {
            self.names.insert(key.into(), Name { project: project.into(), account: account.into(), last: None });
        }
    }

    fn add(&mut self, mut spans: Vec<Span>, now: Time) {
        spans.retain(|s| s.from <= s.to && s.to <= now && now - s.to < Self::KEEP && self.names.contains_key(&s.key));
        spans.append(&mut self.spans);
        spans.sort_by_key(|s| s.from);
        self.keep(spans, MAX_SPANS);
    }
}
