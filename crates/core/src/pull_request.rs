//! A pull request that Claude has opened. It waits for the person's review, so it takes the place of "finished".

use crate::text::{clean, len};
use crate::{Session, SessionReport, SessionStatus, Time};
use serde::{Deserialize, Serialize};

/// What a step or the last message says about one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PullNews {
    /// Its address, or empty if that is not known.
    Opened(String),
    /// Something was pushed. Only counts for one that it has opened before.
    Pushed,
    /// Merged or closed.
    Over,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PullRequest {
    /// Only opened when the person clicks on it (`links::open_pull`). Can be empty.
    pub link: String,
    /// There is something new in it since the latest prompt.
    pub waits: bool,
}

/// Before the number, as GitHub, GitLab, Gitea, Bitbucket and Azure write it.
const PLACES: [&str; 5] = ["/pull/", "/merge_requests/", "/pulls/", "/pull-requests/", "/pullrequest/"];
const SAYS_OPENED: [&str; 9] = ["opened", "created", "raised", "submitted", "ready for review", "for your review", "pr is up", "request is up", "is open"];
/// Then it was somebody else, or it is over.
const SAYS_OTHER: [&str; 8] = ["opened by", "created by", "raised by", "submitted by", "reviewed", "merged", "closed", "not opened"];

/// The last address of a pull request in a text.
pub fn pull_link(text: &str) -> Option<&str> {
    let links = text.match_indices("http").filter_map(|(start, _)| {
        let link = text.get(start..)?;
        let end = link.find(|c: char| c.is_whitespace() || c.is_control() || "\"'<>()[]{}\\`|*".contains(c)).unwrap_or(link.len());
        let link = link.get(..end).filter(|l| l.starts_with("https://") || l.starts_with("http://"))?;
        let number = PLACES.iter().find_map(|place| Some(link.find(place)? + place.len()))?;
        let digits = link.get(number..)?.bytes().take_while(u8::is_ascii_digit).count();
        link.get(..number + digits).filter(|l| digits > 0 && l.len() <= 300)
    });
    links.last()
}

/// From the whole last message: "I opened a pull request: https://...". One that Claude only writes about does not count.
pub fn pull_opened(said: &str) -> Option<PullNews> {
    let lines: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    let is_opened = |line: &str| {
        let small = line.to_lowercase();
        SAYS_OPENED.iter().any(|w| small.contains(w)) && !SAYS_OTHER.iter().any(|w| small.contains(w))
    };
    // The address can have a line of its own below the words.
    let found = lines.iter().enumerate().rev().find_map(|(i, line)| {
        let link = pull_link(line)?;
        let above = i.checked_sub(1).and_then(|i| lines.get(i)).filter(|above| line.trim().len() <= link.len() + 12 && is_about(above));
        (is_opened(line) || above.is_some_and(|above| is_opened(above))).then_some(link)
    });
    found.map(|link| PullNews::Opened(link.to_owned()))
}

fn is_about(line: &str) -> bool {
    let small = line.to_lowercase();
    small.contains("pull request") || small.contains("merge request") || small.split(|c: char| !c.is_alphanumeric()).any(|w| w == "pr" || w == "mr")
}

impl Session {
    /// Returns whether that changes something.
    pub(crate) fn follow_pull(&mut self, report: &SessionReport) -> bool {
        let Some(news) = &report.pull else { return false };
        let old = self.pull.clone();
        match news {
            PullNews::Opened(link) => {
                // The last message can name the same one again, or the address that its step did not tell.
                let link = pull_link(link).map(|l| clean(l, 300)).unwrap_or_default();
                self.pull = Some(PullRequest { link, waits: true });
            }
            PullNews::Pushed => self.pull.iter_mut().for_each(|pull| pull.waits = true),
            PullNews::Over => self.pull = None,
        }
        self.pull != old
    }

    /// It has finished, and its pull request waits for the person.
    pub fn pull_for_you(&self, now: Time) -> Option<&PullRequest> {
        self.pull.as_ref().filter(|pull| pull.waits && self.waits_to_be_seen() && self.status_at(now) == SessionStatus::Finished)
    }
}

impl PullRequest {
    /// "blog #12" for https://github.com/me/blog/pull/12. Empty without an address.
    pub fn name(&self) -> String {
        let Some((place, sign)) = PLACES.iter().find_map(|sign| Some((self.link.find(sign)?, sign))) else { return String::new() };
        let (before, number) = (self.link.get(..place).unwrap_or_default(), self.link.get(place + sign.len()..).unwrap_or_default());
        let project = before.trim_end_matches("/-").rsplit('/').next().unwrap_or_default();
        if project.is_empty() || len(project) > 60 { format!("#{number}") } else { format!("{project} #{number}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_address() {
        for (text, link) in [
            ("Creating...\nhttps://github.com/me/blog/pull/12\n", Some("https://github.com/me/blog/pull/12")),
            (r#"[{"type":"text","text":"{\"html_url\":\"https://git.home.lan/me/blog/pulls/7\"}"}]"#, Some("https://git.home.lan/me/blog/pulls/7")),
            ("see [PR](https://github.com/me/blog/pull/12/files).", Some("https://github.com/me/blog/pull/12")),
            ("http://gitlab.lan/a/b/-/merge_requests/3", Some("http://gitlab.lan/a/b/-/merge_requests/3")),
            ("https://github.com/me/blog/pull/new/branch", None),
            ("https://github.com/me/blog/issues/4", None),
            ("httpx://a/pull/1", None),
            ("", None),
        ] {
            assert_eq!(link, pull_link(text), "{text}");
        }
        let name = |link: &str| PullRequest { link: link.into(), waits: true }.name();
        assert_eq!(["blog #12", "b #3", ""], [name("https://github.com/me/blog/pull/12"), name("http://gitlab.lan/a/b/-/merge_requests/3"), name("")].each_ref().map(|n| &**n));
    }

    #[test]
    fn only_its_own_new_one_counts() {
        const LINK: &str = "https://github.com/me/blog/pull/12";
        for text in ["I opened a pull request: LINK", "Done.\n\n**PR created:** [#12](LINK)", "The pull request is ready for review:\n\nLINK", "PR #12 is up for your review: LINK."] {
            assert_eq!(Some(PullNews::Opened(LINK.into())), pull_opened(&text.replace("LINK", LINK)), "{text}");
        }
        for text in ["I reviewed LINK", "LINK was opened by Dana last week.", "I merged the PR that I opened: LINK", "Look at LINK", "I created the file.\nLINK", "I opened a pull request."] {
            assert_eq!(None, pull_opened(&text.replace("LINK", LINK)), "{text}");
        }
    }
}
