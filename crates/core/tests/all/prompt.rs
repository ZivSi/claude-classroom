use crate::*;
use classroom_core::envelope;
use std::thread;
use std::time::Duration;

struct Life {
    clock: Arc<FakeClock>,
    desk: Arc<PromptDesk>,
}

fn life() -> Life {
    let clock = Arc::new(FakeClock::new(NOON));
    Life { desk: Arc::new(PromptDesk::new(clock.clone())), clock }
}

const NEVER: &dyn Fn() -> bool = &|| false;
const GONE: &dyn Fn() -> bool = &|| true;

impl Life {
    fn ready(&self, reader: &str, sessions: &[&str]) -> Ready {
        self.clock.add(1);
        Ready { id: format!("{reader}{}", self.clock.now()), reader: reader.into(), sent_at: self.clock.now(), sessions: sessions.iter().map(|s| s.to_string()).collect(), done: None }
    }

    /// The computer says that it is there, and hangs up at once.
    fn hello(&self, reader: &str, sessions: &[&str]) {
        assert_eq!(None, self.desk.receive(self.ready(reader, sessions), GONE));
    }
}

#[test]
fn a_prompt_reaches_the_computer_of_its_session_once() {
    let l = life();
    assert!(!l.desk.send("s1", "Go on"), "nobody is there");
    l.hello("a", &["s1"]);
    l.hello("b", &["s2"]);
    assert!(l.desk.can_send("s1") && !l.desk.can_send("s3"));
    assert!(!l.desk.send("s3", "Go on") && !l.desk.send("s1", " \n"));
    assert!(!l.desk.send("s1", &"x".repeat(Prompt::MAX_TEXT + 1)));
    assert!(l.desk.send("s1", " Go on \n"));
    assert!(!l.desk.send("s1", "Twice"), "the first is still on the way");
    assert_eq!(Some(Progress::Sending), l.desk.progress("s1"));

    l.hello("b", &["s2"]);
    let ready = l.ready("a", &["s1"]);
    let prompt = l.desk.receive(ready.clone(), NEVER).unwrap();
    assert_eq!((ready.id.as_str(), "s1", "Go on"), (prompt.to.as_str(), prompt.session_id.as_str(), prompt.text.as_str()));
    assert_eq!(None, l.desk.receive(ready, NEVER), "a copy of an old message");
    l.hello("a", &["s1"]);
    assert_eq!(Some(Progress::Sending), l.desk.progress("s1"));

    let done = Some(Outcome { id: prompt.id, problem: String::new() });
    l.desk.receive(Ready { done, ..l.ready("a", &["s1"]) }, GONE);
    assert_eq!(Some(Progress::Started), l.desk.progress("s1"));
    l.desk.forget("s1");
    assert_eq!(None, l.desk.progress("s1"));
}

#[test]
fn a_thread_is_settled_without_a_word() {
    let l = life();
    l.desk.settle("s1");
    l.hello("a", &["s1"]);
    assert_eq!(None, l.desk.receive(l.ready("a", &["s1"]), GONE), "nobody was there then");
    let settle = |problem: &str| {
        l.desk.settle("s1");
        assert_eq!(None, l.desk.progress("s1"));
        let prompt = l.desk.receive(l.ready("a", &["s1"]), NEVER).unwrap();
        assert!(prompt.settle && prompt.text.is_empty());
        l.desk.receive(Ready { done: Some(Outcome { id: prompt.id, problem: problem.into() }), ..l.ready("a", &["s1"]) }, GONE);
        l.desk.progress("s1")
    };
    assert_eq!(None, settle(""));
    assert!(matches!(settle("Thread x is still running."), Some(Progress::Failed(why)) if why.contains("Settle it there")));
    assert!(l.desk.send("s1", "Go on"), "the person can write to it all the same");
}

#[test]
fn a_question_by_the_way_is_no_prompt() {
    let l = life();
    assert!(!l.desk.ask("s1", "Why?"), "nobody is there");
    l.hello("a", &["s1"]);
    assert!(!l.desk.ask("s1", "  ") && l.desk.ask("s1", " Why? "));
    assert_eq!((None, Some(Progress::Sending)), (l.desk.progress("s1"), l.desk.ask_progress("s1")));
    assert!(!l.desk.ask("s1", "And how?") && !l.desk.settle("s1"), "one after the other");
    let prompt = l.desk.receive(l.ready("a", &["s1"]), NEVER).unwrap();
    // A reporter that does not know this yet starts nothing without a text.
    assert_eq!(("Why?", ""), (&*prompt.aside, &*prompt.text));
    l.desk.receive(Ready { done: Some(Outcome { id: prompt.id, problem: String::new() }), ..l.ready("a", &["s1"]) }, GONE);
    assert_eq!((None, Some(Progress::Started)), (l.desk.progress("s1"), l.desk.ask_progress("s1")));
    assert!(l.desk.send("s1", "Go on"));
    assert_eq!((Some(Progress::Sending), None), (l.desk.progress("s1"), l.desk.ask_progress("s1")));
}

#[test]
fn one_who_waits_gets_it_at_once() {
    let l = life();
    l.hello("a", &["s1"]);
    let (desk, ready) = (l.desk.clone(), l.ready("a", &["s1"]));
    let waiting = thread::spawn(move || desk.receive(ready, NEVER));
    thread::sleep(Duration::from_millis(100));
    let start = std::time::Instant::now();
    assert!(l.desk.send("s1", "Go on"));
    assert_eq!("Go on", waiting.join().unwrap().unwrap().text);
    assert!(start.elapsed() < Duration::from_millis(700));
}

#[test]
fn silence_and_problems_are_told_and_nothing_starts_late() {
    let l = life();
    l.hello("a", &["s1"]);
    assert!(l.desk.send("s1", "Go on"));
    l.clock.add(PromptDesk::PATIENCE + 1);
    assert!(!l.desk.can_send("s1"));
    assert!(matches!(l.desk.progress("s1"), Some(Progress::Failed(_))));
    let desk = l.desk.clone();
    l.hello("a", &["s1"]);
    assert_eq!(None, desk.receive(l.ready("a", &["s1"]), &|| l.clock.now() > NOON + 10 * MINUTE || { l.clock.add(MINUTE); false }));

    l.hello("a", &["s1"]);
    assert!(l.desk.send("s1", "Again"));
    let prompt = l.desk.receive(l.ready("a", &["s1"]), NEVER).unwrap();
    let done = Some(Outcome { id: prompt.id, problem: "No T3 Code".into() });
    l.desk.receive(Ready { done, ..l.ready("a", &["s1"]) }, GONE);
    assert_eq!(Some(Progress::Failed("No T3 Code".into())), l.desk.progress("s1"));
    assert!(l.desk.send("s1", "Once more"));
}

#[test]
fn a_computer_that_starts_one_session_is_still_there_for_the_others() {
    let l = life();
    l.hello("a", &["s1", "s2"]);
    assert!(l.desk.send("s1", "Go on"));
    assert!(l.desk.receive(l.ready("a", &["s1", "s2"]), NEVER).is_some());
    l.clock.add(PromptDesk::LOST_AFTER + SECOND);
    assert!(l.desk.can_send("s2") && l.desk.send("s2", "You too"));
    l.clock.add(PromptDesk::PATIENCE);
    assert!(!l.desk.can_send("s2"), "it never came back");
}

#[test]
fn an_unknown_outcome_changes_nothing() {
    let l = life();
    l.hello("a", &["s1"]);
    assert!(l.desk.send("s1", "Go on"));
    for id in ["", "guess"] {
        l.desk.receive(Ready { done: Some(Outcome { id: id.into(), problem: "x".into() }), ..l.ready("b", &[]) }, GONE);
    }
    assert_eq!(Some(Progress::Sending), l.desk.progress("s1"));
}

#[test]
fn prompts_are_secret_and_not_any_other_message() {
    let (key, other) = (envelope::parse_key(&envelope::new_key()).unwrap(), envelope::parse_key(&envelope::new_key()).unwrap());
    let ready = life().ready("a", &["s1"]);
    let packet = envelope::seal_ready(&ready, &key);
    assert_eq!(Some(ready), envelope::open_ready(&packet, &key));
    assert!(envelope::open_ready(&packet, &other).is_none() && envelope::open_prompt(&packet, &key).is_none() && envelope::open_ask(&packet, &key).is_none());
    let prompt = Prompt { to: "1".into(), id: "2".into(), session_id: "s".into(), text: "Ünï 😀\n$(rm)".into(), settle: false, aside: String::new() };
    let packet = envelope::seal_prompt(&prompt, &key);
    assert_eq!(Some(prompt), envelope::open_prompt(&packet, &key));
    assert!(envelope::open_answer(&packet, &key).is_none() && envelope::open_ready(&packet, &key).is_none());
}

#[test]
fn a_clock_that_is_set_back_does_not_shut_anybody_out() {
    let l = life();
    l.hello("a", &["s1"]);
    l.clock.add(-60 * MINUTE);
    assert!(!l.desk.can_send("s1"), "nobody knows how old that is");
    l.hello("a", &["s1"]);
    assert!(l.desk.can_send("s1") && l.desk.send("s1", "Go on"));
    assert!(l.desk.receive(l.ready("a", &["s1"]), NEVER).is_some());
    // It never says what became of it, and the clock changes once more.
    l.clock.add(-60 * MINUTE);
    l.hello("a", &["s1"]);
    assert!(matches!(l.desk.progress("s1"), Some(Progress::Failed(_))));
    assert!(l.desk.send("s1", "Go on"));
}
