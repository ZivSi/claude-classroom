use crate::{json, text, time, Time};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// A Markdown file that Claude has read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadDoc {
    /// On the computer of the session.
    #[serde(default, deserialize_with = "json::or_default")]
    pub path: String,
    /// Reporter clock: the latest time.
    #[serde(default = "time::never", with = "time::iso")]
    pub at: Time,
    /// The subagent that read it; empty for the main one.
    #[serde(default, deserialize_with = "json::or_default")]
    pub agent: String,
    /// Its type, such as "Explore".
    #[serde(default, deserialize_with = "json::or_default")]
    pub agent_name: String,
}

const MAX: usize = 50; // A report must stay below 64 KB.

impl ReadDoc {
    pub fn is_doc(path: &str) -> bool {
        [".md", ".mdx", ".markdown"].iter().any(|end| {
            path.len().checked_sub(end.len()).and_then(|at| path.as_bytes().get(at..)).is_some_and(|tail| tail.eq_ignore_ascii_case(end.as_bytes()))
        })
    }

    /// Adds what a report knows, latest first. The order in which reports arrive does not matter, because many files are often read at once.
    /// Returns `Cow::Borrowed` if nothing is new.
    pub fn after<'a>(before: &'a [ReadDoc], news: &[ReadDoc]) -> Cow<'a, [ReadDoc]> {
        if news.is_empty() {
            return Cow::Borrowed(before);
        }
        let mut all: Vec<&ReadDoc> = before
            .iter()
            .chain(news)
            .filter(|d| Self::is_doc(&d.path) && text::len(&d.path) <= 400 && !d.path.chars().any(char::is_control))
            .collect();
        // Of the same file and agent, only the latest.
        all.sort_by(|a, b| (&a.path, &a.agent, b.at).cmp(&(&b.path, &b.agent, a.at)));
        all.dedup_by(|a, b| a.path == b.path && a.agent == b.agent);
        all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
        all.truncate(MAX);
        if all.iter().copied().eq(before) {
            return Cow::Borrowed(before);
        }
        Cow::Owned(all.into_iter().cloned().collect())
    }
}

pub(crate) const SLASHES: [char; 2] = ['/', '\\'];

/// A path without the part that is the folder of the session.
pub fn without_own<'a>(path: &'a str, own: &str) -> &'a str {
    let own = own.trim_end_matches(SLASHES);
    match path.split_at_checked(own.len()) {
        Some((start, rest)) if !own.is_empty() && start.eq_ignore_ascii_case(own) && (rest.is_empty() || rest.starts_with(SLASHES)) => rest.trim_start_matches(SLASHES),
        _ => path,
    }
}
