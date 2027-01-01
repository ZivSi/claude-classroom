//! What the app and the reporter share: report format, encryption, and the list of sessions.

#[cfg(not(target_family = "wasm"))]
pub mod envelope;
mod boost;
mod checks;
mod doubt;
mod hidden;
mod insight;
mod job;
mod json;
#[cfg(not(target_family = "wasm"))]
pub mod links;
mod listeners;
#[cfg(not(target_family = "wasm"))]
pub mod local_doc;
pub mod markdown;
pub mod mission;
#[cfg(not(target_family = "wasm"))]
pub mod near;
mod permission;
mod plain_task;
mod plan;
mod planning;
mod productive;
mod proof;
#[cfg(not(target_family = "wasm"))]
mod prompt;
mod pull_request;
mod question;
mod read_doc;
mod resume;
pub mod room_state;
mod session;
mod session_report;
mod session_store;
mod sub_agent;
mod task_name;
mod standing;
mod testing;
pub mod text;
pub mod time;
mod timeline;
mod trouble;
mod unchecked;
mod verdict;
mod way;
mod worry;
mod idea;

pub use boost::{boost_ways, Boost, Boosts, ABOUT_SUGGESTIONS, GO_ON, SHOWN};
pub use checks::TestRun;
pub use doubt::{doubt, Doubt};
pub use insight::{insight_words, Insight, Mood, Trail, NO_NEWS};
pub use job::Job;
pub use permission::{Answer, Ask, AskDesk};
pub use plain_task::{is_automatic, plain_task, small_chat};
#[cfg(not(target_family = "wasm"))]
pub use prompt::{Outcome, Progress, Prompt, PromptDesk, Ready};
pub use question::Question;
pub use read_doc::{without_own, ReadDoc};
pub use session::{Aside, Session, TokenPart, TokenUse, MAX_ABOUT, MAX_ANSWER, OFFLINE_AFTER};
pub use session_report::{SessionReport, SessionStatus, TokenTotals};
pub use session_store::{MAX_RESTING, Goodbye, Look, Nickname, SavedSessions, SessionStore, StatusChange};
pub use sub_agent::SubAgent;
pub use time::{Clock, FakeClock, SystemClock, Time, DAY, HOUR, MINUTE, SECOND};
pub use timeline::{duration, SavedTimeline, Share, Span, SpanKind, Timeline};
pub use productive::{NextStep, Productive, SERIOUS_LESSON, SOFA_LESSON};
pub use plan::{in_view, shorten, Plan, PlanStep, State as StepState, Todo, TodoStep};
pub use pull_request::{pull_link, pull_opened, PullNews, PullRequest};
pub use proof::proof;
pub use task_name::{clean_name, task_name, MAX_NAME};
pub use testing::{is_test, test_word};
pub use trouble::Trouble;
pub use verdict::{Point as DonePoint, Proof, Verdict};
pub use standing::Standing;
pub use way::{Nudge, Offer, Rule};
pub use worry::Worry;
