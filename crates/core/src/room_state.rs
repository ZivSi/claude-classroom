//! What the page of the plugin shows, as the helper sends it, and what the person does there.

use crate::session_store::Look;
use crate::{json, Offer, Rule, Session, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Everybody in the room. Sent whole, whenever something changed. `S`: whoever sends it only borrows the sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, bound(deserialize = "S: Deserialize<'de> + Default"))]
pub struct RoomState<S = Session> {
    #[serde(deserialize_with = "json::objects")]
    pub tables: Vec<S>,
    #[serde(deserialize_with = "json::objects")]
    pub sofa: Vec<S>,
    /// The keys of those on the sofa whose chair stays free.
    #[serde(deserialize_with = "json::list")]
    pub kept: Vec<String>,
    #[serde(deserialize_with = "json::objects")]
    pub helpers: Vec<S>,
    /// What the agents of those at the tables do, by the ids of the agents.
    #[serde(deserialize_with = "json::objects", skip_serializing_if = "Vec::is_empty")]
    pub aides: Vec<S>,
    /// The accounts in the order of their tables.
    #[serde(deserialize_with = "json::list")]
    pub order: Vec<String>,
    /// What the person calls a session, by its key.
    pub names: BTreeMap<String, String>,
    pub theme: String,
    /// Whether a note on the screen says who waits. None: this computer has no notes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<bool>,
    /// The cards say how it goes, and with which steps.
    pub monitoring: bool,
    /// Without the boosts, which are there otherwise.
    pub no_suggestions: bool,
    /// T3 Code does not begin in the classroom.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_start: bool,
    /// The person has heard what the sofa means for a chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub knows_sofa: bool,
    /// Serious mode: no sofa, no high fives, no waving, and a normal walk.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub serious: bool,
    /// Without a sofa, and otherwise as always.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_sofa: bool,
    /// The cards have a button for the files that a Claude has changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed_files: bool,
    /// The teacher looks at the work of the Claudes, now and then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watch: bool,
    /// What came of that, in words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub watched: String,
    /// The classroom asks Claudes what the person would ask, by their own rules.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub knows_way: bool,
    /// Those rules, the newest first, and what it has noticed and is not kept yet. Both only while that is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "json::objects")]
    pub way: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "json::objects")]
    pub offers: Vec<Offer>,
    /// What the person is after, line by line. `because` names the part.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "json::objects")]
    pub agenda: Vec<Rule>,
    /// What the person does not want to be remembered: nothing like it is offered again.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "json::objects")]
    pub never: Vec<Rule>,
    /// In words: what it does for that now, or why it did not work.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub way_says: String,
    /// The person has clicked the note of this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_at: Option<LookAt>,
    /// Other computers whose Claudes T3 Code tells about.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "json::list")]
    pub computers: Vec<Computer>,
}

/// Whom the page is to show, by the key of the session. `at`: when the person asked for that, so that each page goes there once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookAt {
    pub key: String,
    pub at: Time,
}

/// Another computer that the person has connected, for Settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Computer {
    pub id: String,
    pub name: String,
    /// In words, such as "Connected".
    pub state: String,
    /// The person has nothing to do about it.
    pub fine: bool,
    /// It tells nothing right now, so its Claudes look as they did when it last did.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
    /// Not connected yet: this text connects it.
    #[serde(default)]
    pub offer: String,
}

/// The answer to one question: which of its choices, or own words.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    #[serde(default)]
    pub picked: Vec<usize>,
    #[serde(default)]
    pub own: String,
}

/// What the person did on the page. `key` is that of the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "act")]
pub enum RoomAct {
    /// To the sofa.
    Dismiss { key: String },
    /// From the sofa back to its table.
    Return { key: String },
    Remove { key: String },
    /// All who rest there, also those for whom there was no place.
    ClearSofa,
    /// Empty: by its own name again.
    Rename { key: String, name: String },
    Theme { name: String },
    /// The note on the screen that says who waits.
    Notes { on: bool },
    /// How it goes and the steps on the cards.
    Monitoring { on: bool },
    /// The boosts, while advanced monitoring is on.
    Suggestions { on: bool },
    /// T3 Code begins in the classroom.
    Start { on: bool },
    /// Without a sofa and jokes.
    Serious { on: bool },
    /// Whoever is done rests on the sofa. Without it, they leave the room.
    Sofa { on: bool },
    /// The cards have a button for the files that a Claude has changed.
    Files { on: bool },
    /// The teacher looks at the work of the Claudes, now and then.
    Watch { on: bool },
    /// The classroom asks Claudes what the person would ask, by their own rules, and learns those from what they decide.
    Way { on: bool },
    /// A noticed rule is one for good, or only for that time.
    Keep { id: String },
    Drop { id: String },
    /// The person writes a rule, or has one forgotten.
    Rule { text: String },
    Forget { id: String },
    /// A forgotten or refused one is a rule again.
    Back { id: String },
    /// Looks for rules in the CLAUDE.md of this session's project. They come as offers.
    Gather { key: String },
    /// Not this question now.
    NotNow { key: String },
    /// The teacher was wrong about this one.
    Fine { key: String },
    /// Another computer, by its name, or by the pairing link or code that T3 Code has made for it. `user` and `password`: only if it asks for a login.
    Link { text: String, #[serde(default)] user: String, #[serde(default)] password: String },
    /// `key`: the id of that computer.
    Unlink { key: String },
    /// What the person answers to a tip. The helper gives it to the thread in T3 Code.
    /// `id`: the page's own mark for this answer, the same one for each attempt to send it.
    /// `brief`: from the small chat, where long answers have no room.
    Say { key: String, text: String, #[serde(default)] id: String, #[serde(default)] brief: bool, #[serde(default)] stop: bool },
    /// The answer to this tip has arrived.
    Heard { key: String, tip: String },
    /// A question by the way, in a side chat, while it goes on with its work.
    Ask { key: String, text: String, #[serde(default)] id: String },
    /// The answer to what it waits for in T3 Code. `request`: the one that the card has shown. `allow`: only this once.
    Respond { key: String, request: String, #[serde(default)] allow: Option<bool>, #[serde(default)] answers: Vec<Reply> },
    /// Instead of an answer to that request: from now on, Claude decides itself about routine steps in this chat.
    Auto { key: String, request: String },
    /// Its thread in T3 Code. The helper opens it.
    Open { key: String },
    /// Its card is open, so what stands there has to be new. Empty: none is.
    Viewed { key: String },
    /// Its pull request, in the browser of the person.
    Review { key: String },
    /// Closes this page where it stands beside that thread in T3 Code: a maximized page hides the chat.
    Uncover { key: String },
}

impl RoomAct {
    /// Without anything that the person wrote.
    pub fn name(&self) -> &'static str {
        match self {
            RoomAct::Dismiss { .. } => "dismiss",
            RoomAct::Return { .. } => "return",
            RoomAct::Remove { .. } => "remove",
            RoomAct::ClearSofa => "clear sofa",
            RoomAct::Rename { .. } => "rename",
            RoomAct::Theme { .. } => "theme",
            RoomAct::Notes { .. } => "notes",
            RoomAct::Monitoring { .. } => "monitoring",
            RoomAct::Suggestions { .. } => "suggestions",
            RoomAct::Start { .. } => "start",
            RoomAct::Serious { .. } => "serious mode",
            RoomAct::Sofa { .. } => "sofa",
            RoomAct::Files { .. } => "changed files",
            RoomAct::Watch { .. } => "teacher checks",
            RoomAct::Way { .. } => "way",
            RoomAct::Keep { .. } => "keep a rule",
            RoomAct::Drop { .. } => "drop a rule",
            RoomAct::Rule { .. } => "write a rule",
            RoomAct::Forget { .. } => "forget a rule",
            RoomAct::Back { .. } => "bring a rule back",
            RoomAct::Gather { .. } => "gather rules",
            RoomAct::NotNow { .. } => "not now",
            RoomAct::Fine { .. } => "fine",
            RoomAct::Link { .. } => "link",
            RoomAct::Unlink { .. } => "unlink",
            RoomAct::Say { .. } => "say",
            RoomAct::Heard { .. } => "heard",
            RoomAct::Ask { .. } => "ask",
            RoomAct::Respond { .. } => "respond",
            RoomAct::Auto { .. } => "auto",
            RoomAct::Open { .. } => "open",
            RoomAct::Viewed { .. } => "viewed",
            RoomAct::Review { .. } => "review",
            RoomAct::Uncover { .. } => "uncover",
        }
    }
}

impl<'a> RoomState<&'a Session> {
    pub fn new(look: &'a Look, order: Vec<String>, theme: String) -> Self {
        let plain = |all: &'a [Arc<Session>]| all.iter().map(|s| &**s).collect();
        let everybody = look.tables.iter().chain(&look.sofa).chain(&look.helpers);
        RoomState {
            tables: plain(&look.tables),
            sofa: plain(&look.sofa),
            kept: look.kept.iter().map(|s| s.key().to_owned()).collect(),
            helpers: plain(&look.helpers),
            aides: look.aides().map(|s| &**s).collect(),
            order,
            names: everybody.filter(|s| !s.nickname.is_empty()).map(|s| (s.key().to_owned(), s.nickname.clone())).collect(),
            theme,
            notes: None,
            monitoring: false,
            no_suggestions: false,
            no_start: false,
            look_at: None,
            knows_sofa: false,
            serious: false,
            no_sofa: false,
            changed_files: false,
            watch: false,
            watched: String::new(),
            knows_way: false,
            way: Vec::new(),
            offers: Vec::new(),
            never: Vec::new(),
            agenda: Vec::new(),
            way_says: String::new(),
            computers: Vec::new(),
        }
    }
}

impl<S> RoomState<S> {
    /// The same room, with something else in the place of each session.
    pub fn with<'a, T>(&'a self, mut other: impl FnMut(&'a S) -> T) -> RoomState<T> {
        RoomState {
            tables: self.tables.iter().map(&mut other).collect(),
            sofa: self.sofa.iter().map(&mut other).collect(),
            kept: self.kept.clone(),
            helpers: self.helpers.iter().map(&mut other).collect(),
            aides: self.aides.iter().map(&mut other).collect(),
            order: self.order.clone(),
            names: self.names.clone(),
            theme: self.theme.clone(),
            notes: self.notes,
            monitoring: self.monitoring,
            no_suggestions: self.no_suggestions,
            no_start: self.no_start,
            look_at: self.look_at.clone(),
            knows_sofa: self.knows_sofa,
            serious: self.serious, no_sofa: self.no_sofa, changed_files: self.changed_files, watch: self.watch, watched: self.watched.clone(),
            knows_way: self.knows_way, way: self.way.clone(), offers: self.offers.clone(), never: self.never.clone(), agenda: self.agenda.clone(), way_says: self.way_says.clone(),
            computers: self.computers.clone(),
        }
    }
}

impl RoomState {
    pub fn look(&self) -> Look {
        let named = |all: &[Session]| -> Vec<Arc<Session>> {
            let name = |s: &Session| self.names.get(s.key()).cloned().unwrap_or_default();
            all.iter().map(|s| Arc::new(Session { nickname: name(s), ..s.clone() })).collect()
        };
        let sofa = named(&self.sofa);
        let kept = sofa.iter().filter(|s| self.kept.iter().any(|k| k == s.key())).cloned().collect();
        Look { tables: named(&self.tables), kept, sofa, helpers: named(&self.helpers) }
    }
}

/// All of a text with sessions in it, except when their last heartbeats were. In a text of theirs, such quotes have a backslash.
pub fn hash_without_beats(json: &str, hasher: &mut impl Hasher) {
    for (i, part) in json.split("\"lastBeat\":\"").enumerate() {
        let rest = if i == 0 { part } else { part.split_once('"').map_or(part, |(_, rest)| rest) };
        rest.hash(hasher);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_as_it_was_sent() {
        let one = |id: &str, nickname: &str| Arc::new(Session { session_id: id.into(), nickname: nickname.into(), ..Default::default() });
        let (a, b) = (one("a", "Rosie"), one("b", ""));
        let look = Look { tables: vec![a.clone()], sofa: vec![b.clone()], kept: vec![b], helpers: Vec::new() };
        let sent = serde_json::to_string(&RoomState::new(&look, vec!["me".into()], "Smirks".into())).unwrap();
        let state: RoomState = serde_json::from_str(&sent).unwrap();
        let back = state.look();
        assert_eq!((&look.tables, &look.sofa, &look.kept), (&back.tables, &back.sofa, &back.kept));
        assert_eq!(RoomState::default(), serde_json::from_str::<RoomState>("{}").unwrap());
        let act = serde_json::to_string(&RoomAct::Rename { key: "a".into(), name: "Bo".into() }).unwrap();
        assert_eq!(r#"{"act":"rename","key":"a","name":"Bo"}"#, act);
        // A page from before an update says more.
        let uncover = RoomAct::Uncover { key: "a".into() };
        assert_eq!(uncover, serde_json::from_str(r#"{"act":"uncover","key":"a","late":true}"#).unwrap());
    }
}
