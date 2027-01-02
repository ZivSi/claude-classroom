//! How a Claude sees its own work: it is asked now and then, in a side chat that is gone again afterwards (`remote::ask_itself`), and soon if its card
//! is open. On another computer, that is all we get: no hook of ours can go along with its prompts there. It answers in the same lines that a Claude of this computer writes (`hook_translator::sort_out`).
//! That costs tokens, so only while advanced monitoring is on, somebody looks at the room, and the Claude has done something new.

use super::room::lock;
use crate::hook_translator::{self, Words};
use classroom_core::{Session, SessionReport, SessionStatus, Standing, StepState, Time, MINUTE, SECOND};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A short answer is over before this, and needs no question.
const FIRST: (i64, u32) = (15 * SECOND, 1);
/// And then again after so long, with so many new steps. The person wants to know exactly, also if that costs tokens.
const AGAIN: (i64, u32) = (MINUTE, 2);
/// While its card is open.
const IN_VIEW: (i64, u32) = (20 * SECOND, 1);
/// While its card is open, and it has just written something.
const AT_NEWS: i64 = 10 * SECOND;
/// When a question fails, the next one to the same Claude most likely does too, for example because the limit of its account is reached.
const AFTER_FAILURE: i64 = 2 * MINUTE;
/// So long an answer may take: its side chat is gone before the same Claude is asked `AGAIN`. One call to T3 Code, the last one, takes 10 seconds at most.
/// Less would throw away what has cost its tokens already, and nobody else waits for it (`HOLDS`).
pub const PATIENCE: i64 = AGAIN.0 - 10 * SECOND;
/// So long a question holds up those to others, so that not all are asked at once. After that it is slow, and the next one begins beside it.
/// Six Claudes still get their minute if all of them are slow.
const HOLDS: i64 = AGAIN.0 / 6;

/// One question to one Claude.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub key: String,
    pub environment: String,
    pub thread: String,
    /// All that it is asked.
    pub text: String,
    task_sent_at: Time,
    steps: u32,
    /// What it had written last.
    said: String,
    /// The step that it was at.
    present: String,
    is_viewed: bool,
}

/// When somebody was asked last.
struct Asked {
    task: Time,
    steps: u32,
    at: Time,
    said: String,
    /// How often it was asked although nothing new was there.
    in_vain: u32,
    /// It is not asked before that.
    rests_until: Time,
}

/// A question without an answer yet.
struct Open {
    key: String,
    is_viewed: bool,
    since: Time,
}

#[derive(Default)]
pub struct Itself {
    /// One begins at a time, and whoever is in view waits for nobody else. Nobody is asked while its own question is open.
    open: Mutex<Vec<Open>>,
    asked: Mutex<HashMap<String, Asked>>,
    /// Whose card is open.
    viewed: Mutex<String>,
}

impl Itself {
    pub fn view(&self, key: String) {
        if let Some(last) = lock(&self.asked).get_mut(&key) {
            (last.rests_until, last.in_vain) = (0, 0);
        }
        *lock(&self.viewed) = key;
    }

    pub fn is_viewed(&self, key: &str) -> bool {
        *lock(&self.viewed) == key
    }

    /// Whom to ask now: the one in view, or else whoever has waited longest. Call `ends` after it.
    pub fn next(&self, sessions: &[Arc<Session>], now: Time) -> Option<Question> {
        let viewed = lock(&self.viewed).clone();
        let (mut asked, mut open) = (lock(&self.asked), lock(&self.open));
        // The clock can have been set back meanwhile.
        let is_held = open.iter().any(|o| !o.is_viewed && (0..HOLDS).contains(&(now - o.since)));
        asked.retain(|key, _| sessions.iter().any(|s| s.key() == key));
        let since = |s: &Session| match asked.get(s.key()) {
            Some(last) if last.task == s.task_sent_at => (last.at, last.steps, if s.key() == viewed { IN_VIEW } else { AGAIN }),
            _ => (s.task_sent_at, 0, FIRST),
        };
        let is_due = |s: &Session| {
            let (at, steps, (patience, news)) = since(s);
            // A step that still runs is news too, if it began after that.
            let running = u32::from(!s.action_done && !s.action.is_empty() && s.action_since > at);
            // Whoever looks at it wants to know what a long silence means, and what new words mean.
            let is_in_view = s.key() == viewed && asked.contains_key(s.key());
            let has_written = || asked.get(s.key()).is_some_and(|last| last.said != s.said);
            now - at >= patience && s.trail.steps() + running >= steps + news || is_in_view && (now - at >= MINUTE << asked.get(s.key()).map_or(0, |last| last.in_vain.saturating_sub(1)).min(3) || now - at >= AT_NEWS && has_written())
        };
        // An agent of another chat is asked by that one, and a side chat has no side chat.
        let can_tell = |s: &Session| s.t3_parent.is_none() && !s.is_aside() && !s.is_away() && s.status_at(now) == SessionStatus::Working && !s.is_waiting(now) && !s.waits_for_others();
        // Whoever comes into view gets a question of its own, also if an earlier one hangs.
        let is_open = |s: &Session| open.iter().any(|o| o.key == s.key() && (o.is_viewed || s.key() != viewed));
        let is_free = |s: &Session| (s.key() == viewed || !is_held) && !is_open(s) && asked.get(s.key()).is_none_or(|last| now >= last.rests_until);
        let session = sessions.iter().filter(|s| is_free(s) && can_tell(s) && is_due(s)).min_by_key(|s| (s.key() != viewed, since(s).0))?;
        let question = Question { key: session.key().into(), environment: session.t3_environment.clone()?, thread: session.t3_thread.clone()?, text: question(session, now), task_sent_at: session.task_sent_at, steps: session.trail.steps(), said: session.said.clone(), present: session.present_step().into(), is_viewed: session.key() == viewed };
        let in_vain = asked.get(session.key()).filter(|last| last.steps == session.trail.steps() && last.said == session.said && last.task == session.task_sent_at).map_or(0, |last| last.in_vain + 1);
        asked.insert(question.key.clone(), Asked { in_vain, task: session.task_sent_at, steps: session.trail.steps(), at: now, said: session.said.clone(), rests_until: 0 });
        open.push(Open { key: question.key.clone(), is_viewed: question.is_viewed, since: now });
        Some(question)
    }

    pub fn ends(&self, question: &Question, went_well: bool, now: Time) {
        if let Some(last) = lock(&self.asked).get_mut(&question.key).filter(|_| !went_well) {
            last.rests_until = now + AFTER_FAILURE;
        }
        lock(&self.open).retain(|o| (&o.key, o.is_viewed) != (&question.key, question.is_viewed));
    }

    #[cfg(test)]
    fn is_over(&self) {
        lock(&self.open).clear();
    }
}

/// With what it has said before, and what the room knows: then it seldom has to look at its chat first, which costs the most.
fn question(s: &Session, now: Time) -> String {
    let steps: Vec<String> = s.steps(now).iter().zip(s.told_words()).map(|(step, words)| format!("{words} ({})", match step.state { StepState::Done => "done", StepState::Now => "now", _ => "open" })).collect();
    let runs = if s.action_done { "nothing, it thinks".into() } else { format!("{} (for {} s)", s.activity, (now - s.action_since).max(0) / SECOND) };
    let known: String = [("It wrote last", &s.said), ("It runs now", &runs), ("Its steps", &steps.join(" > "))].iter().filter(|(_, words)| !words.is_empty()).map(|(name, words)| format!("\n{name}: {words}")).collect();
    format!("{}\n\nWhat the user can see of the main work right now:{known}\nTool calls since the task began: {}", asked_before(s), s.trail.steps())
}

fn asked_before(s: &Session) -> String {
    let now = s.standing.as_ref().map_or("", |now| &now.words);
    hook_translator::ask_itself(&[("TASK", &s.task_name), ("DOING", now), ("BLOCKED", &s.blocker), ("TIP", if s.tip_answered { "" } else { &s.tip })])
}

/// What its answer changes. Nothing: the person has written something new meanwhile, or its turn is over, or it said nothing of use.
pub fn learn(question: &Question, session: &Session, words: Words, now: Time) -> Vec<SessionReport> {
    let is_same = session.task_sent_at == question.task_sent_at && session.status_at(now) == SessionStatus::Working;
    if !is_same || (&words.tip, &words.name, &words.todo, &words.blocker, &words.standing) == (&None, &None, &None, &None, &None) {
        return Vec::new();
    }
    // It has written something meanwhile, and that is newer than its answer.
    let is_newer = session.said != question.said;
    let mut todo = words.todo;
    // One from before the latest prompt can be about something else.
    if session.has_plan() && !session.has_old_plan() {
        // Its own list is better than what it remembers of it, and each answer has other words for the same steps.
        todo.iter_mut().for_each(|t| (t.all, t.told, t.steps) = (false, false, Vec::new()));
    }
    // Or its work has gone on to another step meanwhile.
    let has_moved = !question.present.is_empty() && session.present_step() != question.present;
    if is_newer || has_moved {
        todo.iter_mut().for_each(|t| t.now = None);
    }
    let about = SessionReport {
        // Right after what is known, by the clock of those reports: it must not overtake what the chat itself does meanwhile.
        sent_at: session.last_sent_at + 1,
        machine: session.machine.clone(),
        session_id: session.key().into(),
        t3_environment: session.t3_environment.clone(),
        t3_thread: session.t3_thread.clone(),
        if_working: true,
        ..Default::default()
    };
    // A name comes in a report of its own.
    let name = words.name.map(|name| SessionReport { task_name: Some(name), ..about.clone() });
    // It was asked before it has read what the person answered. A new wish still comes with its own words.
    let tip = words.tip.filter(|_| !session.tip_answered && !is_newer);
    let standing = words.standing.filter(|_| !has_moved).map(|s| Standing { steps: question.steps, ..s });
    let todo = todo.filter(|t| t.now.is_some() || !t.steps.is_empty());
    let blocker = words.blocker.filter(|_| !is_newer);
    name.into_iter().chain([SessionReport { tip, todo, blocker, standing, ..about }]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::itself;
    use crate::hook_translator::sort_out;
    use classroom_core::{SessionStore, SystemClock};

    fn report(key: &str, at: Time) -> SessionReport {
        SessionReport { session_id: key.into(), machine: "box".into(), sent_at: at, status: Some(SessionStatus::Working), t3_environment: Some("far".into()), t3_thread: Some(format!("t-{key}")), ..Default::default() }
    }

    /// Works since so long, with so many steps.
    fn work(store: &SessionStore, key: &str, since: Time, steps: i64) {
        store.apply(&SessionReport { task: Some("Fix the login".into()), ..report(key, since) });
        more(store, key, since, steps);
    }

    fn more(store: &SessionStore, key: &str, since: Time, steps: i64) {
        for step in 1..=steps {
            store.apply(&SessionReport { action: Some("cargo test".into()), action_done: true, call: Some(format!("{since}-{step}")), ..report(key, since + step) });
        }
    }

    #[test]
    fn asks_only_who_works_and_has_news() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let next = |at: Time| {
            let found = itself.next(&store.snapshot(), at).map(|q| q.key);
            itself.is_over();
            found
        };
        work(&store, "a", now - 10 * SECOND, 9);
        work(&store, "b", now - 40 * SECOND, 0);
        assert_eq!(None, next(now), "too new, or no step");
        // One long command, right from the start.
        let long = SessionStore::new(Arc::new(SystemClock));
        work(&long, "l", now - 30 * SECOND, 0);
        long.apply(&SessionReport { action: Some("cargo build".into()), ..report("l", now - 25 * SECOND) });
        assert_eq!(Some("l".into()), Itself::default().next(&long.snapshot(), now).map(|q| q.key));
        work(&store, "c", now - 50 * SECOND, 3);
        assert_eq!((Some("c".into()), None), (next(now), next(now + SECOND)));
        assert_eq!((Some("a".into()), None), (next(now + 15 * SECOND), next(now + 6 * MINUTE)), "nothing new");
        more(&store, "c", now, 5);
        assert_eq!((None, Some("c".into())), (next(now + 50 * SECOND), next(now + MINUTE + SECOND)));
        // Its card is open.
        more(&store, "a", now - 5 * SECOND, 10);
        more(&store, "c", now + 50, 6);
        itself.view("c".into());
        assert_eq!([None, Some("c".into())], [next(now + 70 * SECOND).filter(|key| key == "c"), next(now + 82 * SECOND)]);
        itself.view(String::new());
        store.apply(&SessionReport { status: Some(SessionStatus::Finished), ..report("a", now + 9) });
        store.apply(&SessionReport { t3_parent: Some("t-c".into()), ..report("b", now + 9) });
        more(&store, "a", now - 5 * SECOND, 20);
        store.apply(&SessionReport { status: Some(SessionStatus::Finished), ..report("c", now + 60) });
        more(&store, "b", now + 10, 20);
        assert_eq!(None, next(now + 9 * MINUTE), "done, or an agent");
    }

    #[test]
    fn one_question_at_a_time() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        work(&store, "a", now - MINUTE, 3);
        work(&store, "b", now - MINUTE, 3);
        assert!(itself.next(&store.snapshot(), now).is_some() && itself.next(&store.snapshot(), now).is_none());
        itself.is_over();
        assert!(itself.next(&store.snapshot(), now).is_some());
    }

    #[test]
    fn who_does_not_answer_delays_nobody() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let next = |at: Time| itself.next(&store.snapshot(), at);
        for (i, key) in ["a", "b", "c"].into_iter().enumerate() {
            work(&store, key, now - MINUTE + i as i64 * SECOND, 3);
        }
        let hangs = next(now).unwrap();
        assert_eq!(("a", None), (&*hangs.key, next(now + HOLDS - 1)));
        assert_eq!(Some("b".into()), next(now + HOLDS).map(|q| q.key));
        // Nobody has two questions at once, however much is new.
        more(&store, "a", now + SECOND, 9);
        assert_eq!((Some("c".into()), None), (next(now + 2 * HOLDS).map(|q| q.key), next(now + 2 * MINUTE)));
        // Its own end counts, and not that of another one.
        itself.ends(&hangs, true, now + 2 * MINUTE);
        assert_eq!((Some("a".into()), None), (next(now + 2 * MINUTE).map(|q| q.key), next(now + 3 * MINUTE)));
        // The next card that is opened does not wait for the one before.
        itself.is_over();
        for (key, at) in [("b", now + 4 * MINUTE), ("c", now + 4 * MINUTE + SECOND)] {
            more(&store, key, at, 9);
            itself.view(key.into());
            assert_eq!(Some(key.into()), next(at).map(|q| q.key));
        }
        // A clock that was set back holds up nobody.
        itself.is_over();
        itself.view(String::new());
        more(&store, "a", now + 5 * MINUTE, 9);
        more(&store, "b", now + 5 * MINUTE, 9);
        lock(&itself.open).push(Open { key: "x".into(), is_viewed: false, since: now + 60 * MINUTE });
        assert!(next(now + 6 * MINUTE).is_some());
    }

    #[test]
    fn whoever_is_in_view_is_asked_as_soon_as_there_is_news() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let next = |at: Time| itself.next(&store.snapshot(), at);
        let says = |words: &str, at: Time| assert!(store.apply(&SessionReport { said: Some(words.into()), ..report("a", at) }));
        for key in ["a", "b"] {
            work(&store, key, now - MINUTE, 3);
        }
        // A slow answer of another one does not hold it up.
        let other = next(now).unwrap();
        itself.view(if other.key == "a" { "b".into() } else { "a".into() });
        let first = next(now).unwrap();
        assert!(first.key != other.key && next(now + SECOND).is_none());
        itself.is_over();
        // It writes something, or is silent for long.
        itself.view("a".into());
        let first = (0..2).find_map(|i| next(now + 30 * SECOND + i)).filter(|q| q.key == "a").unwrap_or(first);
        itself.is_over();
        let asked = lock(&itself.asked).get("a").unwrap().at;
        says("I look at the server now.", now + 10);
        assert_eq!((None, Some("a".to_owned())), (next(asked + 9 * SECOND).map(|q| q.key), next(asked + 11 * SECOND).map(|q| q.key)));
        itself.is_over();
        assert_eq!((None, Some("a".to_owned())), (next(asked + 40 * SECOND).filter(|q| q.key == "a").map(|q| q.key), { itself.is_over(); next(asked + 72 * SECOND).map(|q| q.key) }));
        itself.is_over();
        // What it has written since the question is newer than the answer, but what it does is not known in any other way.
        let one = store.at_work("a").unwrap();
        let old = Question { key: "a".into(), task_sent_at: one.task_sent_at, said: "Before".into(), ..first };
        let news = learn(&old, &one, sort_out("DOING: Reads the log\nSTEP: Read\nBLOCKED: No key\nTIP: Give me a key"), now);
        assert_eq!((None, None, true), (news[0].tip.clone(), news[0].blocker.clone(), news[0].todo.is_none() && news[0].standing.is_some()));
        // After a failure, it is not asked for a while, unless the person opens its card.
        let failed = next(asked + 200 * SECOND).filter(|q| q.key == "a").unwrap();
        itself.ends(&failed, false, asked + 200 * SECOND);
        let is_asked = |at: Time| next(at).is_some_and(|q| { itself.is_over(); q.key == "a" });
        assert!(!is_asked(asked + 300 * SECOND) && !is_asked(asked + 301 * SECOND));
        itself.view("a".into());
        assert!(is_asked(asked + 302 * SECOND));
    }

    #[test]
    fn its_answer_is_on_the_card_until_it_is_over() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let one = || store.at_work("a").unwrap();
        work(&store, "a", now - MINUTE, 3);
        let question = itself.next(&store.snapshot(), now).unwrap();
        let said = "TASK: Login fix\nSTEPS: Read code (to see it) > Fix login (it fails) > Run tests (to be sure)\nSTEP: Fix login\nBLOCKED: The test server is down\nTIP: Start the test server";
        let tell = |reports: Vec<SessionReport>| assert!(!reports.is_empty() && reports.iter().all(|r| store.apply(r)));
        tell(learn(&question, &one(), sort_out(said), now));
        let s = one();
        assert_eq!(("Login fix", "The test server is down", Some("Start the test server"), 3), (&*s.task_name, &*s.blocker, s.wish(), s.steps(now).len()));
        assert_eq!((SessionStatus::Working, "cargo test"), (s.status, &*s.action), "what it does stays");
        // The next answer has other words for its steps, and it goes on with the last one.
        tell(learn(&question, &s, sort_out("STEPS: Look > Repair > Test\nSTEP: Run tests\nBLOCKED: nothing\nTIP: nothing, I'm good"), now));
        assert_eq!((3, "", None), (one().steps(now).len(), &*one().blocker, one().wish()));
        assert_eq!("Run tests", one().steps(now).iter().find(|s| s.state == classroom_core::StepState::Now).unwrap().words);

        // What the person has answered does not come back in other words, and the first name stays.
        tell(learn(&question, &one(), sort_out("TASK: Repair the login\nDOING: Runs the tests to see the error\nSTATE: stuck\nTIP: Give me a server"), now));
        let s = one();
        let standing = s.standing(now).unwrap();
        assert_eq!(("Runs the tests to see the error", "Stuck", Some("Give me a server")), (&*standing.words, &*standing.state, s.wish()));
        assert!(itself::asked_before(&s).contains("DOING: Runs the tests to see the error") && itself::asked_before(&s).contains("TIP: Give me a server"));
        let whole = itself::question(&s, now);
        assert!(whole.starts_with(&itself::asked_before(&s)) && whole.contains("Its steps: Read code (done)") && whole.ends_with("since the task began: 3"), "{whole}");
        store.answer_tip("a", "Give me a server");
        tell(learn(&question, &one(), sort_out("TASK: Other name\nSTATE: working\nTIP: A server, please"), now));
        assert_eq!(("Login fix", "Give me a server"), (&*one().task_name, &*one().tip));

        store.apply(&SessionReport { blocker: Some("No key".into()), ..report("a", now) });
        assert_eq!("No key", one().blocker);
        store.apply(&SessionReport { said: Some("I found the key.".into()), ..report("a", now + 1) });
        assert_eq!("", one().blocker, "it goes on");
        // Too late: the person has written something else, or its turn is over.
        let none = || learn(&question, &one(), sort_out(said), now).is_empty();
        assert!(!none() && learn(&question, &one(), sort_out("I am working on it."), now).is_empty());
        store.apply(&SessionReport { status: Some(SessionStatus::Finished), ..report("a", now + 2) });
        assert!(none());
        store.apply(&SessionReport { task: Some("Now write the docs for all of it, please".into()), ..report("a", now + 3) });
        assert!(none());
    }

    /// What an answer changes of the steps of a Claude.
    fn steps_after(store: &SessionStore, question: &Question, said: &str, now: Time) -> Vec<(String, classroom_core::StepState)> {
        learn(question, &store.at_work("a").unwrap(), sort_out(said), now).iter().for_each(|r| _ = store.apply(r));
        store.at_work("a").unwrap().steps(now).into_iter().map(|s| (s.words, s.state)).collect()
    }

    #[test]
    fn a_late_answer_does_not_bring_back_a_step() {
        use classroom_core::StepState::*;
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        let acts = |action: &str, at: Time| assert!(store.apply(&SessionReport { action: Some(action.into()), action_done: true, ..report("a", at) }));
        work(&store, "a", now - MINUTE, 0);
        store.apply(&SessionReport { todo: sort_out("STEPS: Read code > Fix bug > Run tests").todo, ..report("a", now - 50 * SECOND) });
        acts("read a.rs", now - 40 * SECOND);
        let question = itself.next(&store.snapshot(), now).unwrap();
        // It goes on while it is asked.
        acts("edit a.rs", now - 30 * SECOND);
        let states = |said: &str, question: &Question| steps_after(&store, question, said, now).into_iter().map(|s| s.1).collect::<Vec<_>>();
        assert_eq!(vec![Done, Now, Next], states("STEP: Read code\nDOING: Reads the parser", &question));
        assert!(store.at_work("a").unwrap().standing.is_none(), "these words are about the step before");
        // Asked after that, it knows better.
        itself.is_over();
        more(&store, "a", now, 3);
        let question = itself.next(&store.snapshot(), now + 2 * MINUTE).unwrap();
        assert_eq!(vec![Now, Next, Next], states("STEP: Read code", &question));
    }

    #[test]
    fn it_is_asked_with_the_whole_words_of_its_steps() {
        let (store, itself) = (SessionStore::new(Arc::new(SystemClock)), Itself::default());
        let now = classroom_core::time::now();
        work(&store, "a", now - MINUTE, 3);
        store.apply(&SessionReport { todo: sort_out("STEPS: Set up database > Clean up the code > Log in").todo, ..report("a", now) });
        let question = itself.next(&store.snapshot(), now).unwrap();
        assert!(question.text.contains("Its steps: Set up database (now) > Clean up the code (open) > Log in (open)"), "{}", question.text);
        assert_eq!(classroom_core::StepState::Now, steps_after(&store, &question, "STEP: Clean up the code", now)[1].1);
    }
}
