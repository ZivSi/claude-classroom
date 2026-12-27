//! What the page of the plugin shows, as the helper sends it, and what the person does there.

use crate::session_store::Look;
use crate::{json, Session};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Everybody in the room. Sent whole, whenever something changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoomState {
    #[serde(deserialize_with = "json::list")]
    pub tables: Vec<Session>,
    #[serde(deserialize_with = "json::list")]
    pub sofa: Vec<Session>,
    /// The keys of those on the sofa whose chair stays free.
    #[serde(deserialize_with = "json::list")]
    pub kept: Vec<String>,
    #[serde(deserialize_with = "json::list")]
    pub helpers: Vec<Session>,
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
    /// Productive mode is wanted, whenever advanced monitoring is on.
    pub productive: bool,
}

/// What the person did on the page. `key` is that of the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "act")]
pub enum RoomAct {
    /// To the sofa.
    Dismiss { key: String },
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
    Productive { on: bool },
    /// What the person answers to a tip. The helper gives it to the thread in T3 Code.
    Say { key: String, text: String },
    /// Its thread in T3 Code. The helper opens it.
    Open { key: String },
    /// Closes this page where it stands beside that thread in T3 Code: a maximized page hides the chat.
    Uncover { key: String },
}

impl RoomState {
    pub fn new(look: &Look, order: Vec<String>, theme: String) -> RoomState {
        let plain = |all: &[Arc<Session>]| all.iter().map(|s| (**s).clone()).collect();
        let everybody = look.tables.iter().chain(&look.sofa).chain(&look.helpers);
        RoomState {
            tables: plain(&look.tables),
            sofa: plain(&look.sofa),
            kept: look.kept.iter().map(|s| s.key().to_owned()).collect(),
            helpers: plain(&look.helpers),
            order,
            names: everybody.filter(|s| !s.nickname.is_empty()).map(|s| (s.key().to_owned(), s.nickname.clone())).collect(),
            theme,
            notes: None,
            monitoring: false,
            productive: false,
        }
    }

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
        assert_eq!(RoomState::default(), serde_json::from_str("{}").unwrap());
        let act = serde_json::to_string(&RoomAct::Rename { key: "a".into(), name: "Bo".into() }).unwrap();
        assert_eq!(r#"{"act":"rename","key":"a","name":"Bo"}"#, act);
        // A page from before an update says more.
        let uncover = RoomAct::Uncover { key: "a".into() };
        assert_eq!(uncover, serde_json::from_str(r#"{"act":"uncover","key":"a","late":true}"#).unwrap());
    }
}
