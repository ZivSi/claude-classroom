use crate::*;
use classroom_core::envelope;
use std::thread;
use std::time::Duration;
use SessionStatus::*;

struct Desk {
    t: Test,
    desk: Arc<AskDesk>,
}

fn desk() -> Desk {
    let t = test();
    Desk { desk: Arc::new(AskDesk::new(t.store.clone(), t.clock.clone())), t }
}

const NEVER: &dyn Fn() -> bool = &|| false;

impl Desk {
    fn question(&self, id: &str, call: &str) -> Ask {
        Ask {
            id: id.into(),
            sent_at: self.t.now(),
            session_id: "s1".into(),
            agent: String::new(),
            call: call.into(),
            tool: "Bash".into(),
            text: "ls".into(),
            asked_at: time::MIN,
        }
    }

    fn report(&self, status: SessionStatus, call: &str, action_done: bool) {
        self.t.clock.add(SECOND);
        self.t.store.apply(&SessionReport { call: some(call), activity: some("Allow Bash: ls?"), action_done, ..self.t.report(Some(status), 0) });
    }

    /// Waits in another thread, and returns when the question has arrived.
    fn receive(&self, ask: Ask) -> thread::JoinHandle<(Option<Answer>, bool)> {
        let (desk, news) = (self.desk.clone(), std::sync::mpsc::channel());
        self.desk.on_changed(Box::new(move || {
            let _ = news.0.send(());
        }));
        let waiting = thread::spawn(move || desk.receive(ask, NEVER));
        news.1.recv_timeout(Duration::from_secs(5)).unwrap();
        waiting
    }

    fn asks(&self) -> Vec<String> {
        self.desk.for_session("s1").iter().map(|a| a.id.clone()).collect()
    }
}

#[test]
fn an_answer_reaches_the_one_who_asked() {
    for allow in [true, false] {
        let d = desk();
        d.report(NeedsYou, "c", false);
        let waiting = d.receive(d.question("1", "c"));
        assert_eq!(["1"], *d.asks());
        assert!(d.desk.answer("1", allow));
        let answer = (Some(Answer { id: "1".into(), allow }), true);
        assert_eq!(answer, waiting.join().unwrap());
        // The first answer counts, also if the connection broke and it asks again.
        assert!(!d.desk.answer("1", !allow));
        assert_eq!(answer, d.desk.receive(d.question("1", "c"), NEVER));
        assert!(d.asks().is_empty());
        assert_eq!(Working, d.t.only().status);
    }
}

#[test]
fn an_answer_at_the_computer_ends_the_question() {
    let d = desk();
    d.report(NeedsYou, "c", false);
    let waiting = d.receive(d.question("1", "c"));
    d.t.clock.add(10 * SECOND);
    assert_eq!(1, d.asks().len());
    d.report(Working, "c", true);
    assert!(d.asks().is_empty());
    assert_eq!((None, false), waiting.join().unwrap());
    assert!(!d.desk.answer("1", true));
}

#[test]
fn nobody_can_answer_when_nobody_waits() {
    let d = desk();
    d.report(NeedsYou, "c", false);
    assert_eq!((None, false), d.desk.receive(d.question("1", "c"), &|| true));
    d.t.clock.add(AskDesk::LOST_AFTER + SECOND);
    assert!(d.asks().is_empty());
    assert!(!d.desk.answer("1", true));
    assert!(!d.desk.answer("unknown", true));
}

#[test]
fn an_answer_goes_to_the_latest_of_the_same_questions() {
    let d = desk();
    let ask = |id: &str| Ask { asked_at: d.t.now(), ..d.question(id, "c") };
    d.report(NeedsYou, "c", false);
    let first = d.receive(ask("1"));
    // Refused at the computer, and Claude tries again. Nobody told the first one.
    d.report(Working, "c", false);
    d.report(NeedsYou, "c", false);
    let second = d.receive(ask("2"));
    assert_eq!(["2"], *d.asks());
    assert_eq!((None, false), first.join().unwrap());
    assert!(d.desk.answer("2", true));
    assert_eq!(Some(true), second.join().unwrap().0.map(|a| a.allow));
    assert_eq!(Working, d.t.only().status);

    // The same command twice at the same moment: each of them waits.
    let d = desk();
    d.report(NeedsYou, "c", false);
    let ask = |id: &str| Ask { asked_at: d.t.now(), ..d.question(id, "c") };
    let both = [d.receive(ask("1")), d.receive(ask("2"))];
    for (id, status) in [("1", NeedsYou), ("2", Working)] {
        assert!(d.desk.answer(id, true), "{id}");
        assert_eq!(status, d.t.only().status);
    }
    assert!(both.into_iter().all(|w| w.join().unwrap().0.is_some()));
    // An answer that nobody has fetched yet, because the connection broke, is still there.
    d.t.clock.add(SECOND);
    d.report(NeedsYou, "c", false);
    let third = d.receive(ask("3"));
    assert_eq!(Some(true), d.desk.receive(ask("1"), NEVER).0.map(|a| a.allow));
    assert!(d.desk.answer("3", false));
    third.join().unwrap();
}

#[test]
fn a_question_counts_even_if_its_report_was_overtaken() {
    let d = desk();
    d.report(Working, "", false);
    d.receive(Ask { asked_at: d.t.now() - 5 * MINUTE, ..d.question("old", "x") });
    assert_eq!(Working, d.t.only().status);
    d.receive(Ask { asked_at: d.t.now(), ..d.question("1", "c") });
    assert_eq!((NeedsYou, "Allow Bash?"), (d.t.only().status, d.t.only().activity.as_str()));
    d.report(NeedsYou, "c", false);
    assert_eq!([some("Allow Bash: ls?")], *d.t.only().questions.iter().map(|q| q.activity.clone()).collect::<Vec<_>>());
    assert!(d.desk.answer("1", false));
    assert_eq!(Working, d.t.only().status);
}

#[test]
fn other_questions_stay_open_after_an_answer() {
    let d = desk();
    for (id, call) in [("1", "c"), ("2", "d")] {
        d.report(NeedsYou, call, false);
        d.receive(d.question(id, call));
    }
    assert!(d.desk.answer("1", true));
    assert_eq!(NeedsYou, d.t.only().status);
    assert_eq!(["2"], *d.asks());
}

#[test]
fn one_kind_of_message_cannot_pass_for_another() {
    let d = desk();
    let key = envelope::parse_key(&envelope::new_key()).unwrap();
    let (question, yes) = (d.question("1", "c"), Answer { id: "1".into(), allow: true });
    let (ask, answer) = (envelope::seal_ask(&question, &key), envelope::seal_answer(&yes, &key));
    assert_eq!(Some(question), envelope::open_ask(&ask, &key));
    assert_eq!(Some(yes), envelope::open_answer(&answer, &key));
    assert_eq!(None, envelope::open_answer(&ask, &key));
    assert_eq!(None, envelope::open_ask(&answer, &key));
    assert_eq!(Err(envelope::Refusal::NotAReport), envelope::open_report(&ask, &key));
    assert_eq!(None, envelope::open_answer(&answer, &envelope::parse_key(&envelope::new_key()).unwrap()));
}

#[test]
fn the_whole_input_is_shown_or_nothing() {
    assert_eq!(
        some("rm -rf x\n\ndescription: List files\n\ndangerouslyDisableSandbox: true"),
        Ask::describe(r#"{"description":"List files","command":"rm -rf x","dangerouslyDisableSandbox":true}"#)
    );
    // Nothing is left out or changed: the order, a name that comes twice, numbers, lists.
    assert_eq!(some("z: 1.50\n\na: [1, {\"b\":2}]\n\na: x"), Ask::describe(r#" {"z" : 1.50, "a":[1, {"b":2}], "a":"x"} "#));
    assert_eq!((some("[1, 2]"), some("\"x\"")), (Ask::describe(" [1, 2] "), Ask::describe("\"x\"")));
    for bad in ["", "{", "{\"a\"}", "{\"command\":\"\\ud83d\"}", "nonsense", "{} x"] {
        assert_eq!(None, Ask::describe(bad));
    }
    assert_eq!(None, Ask::describe(&format!("{{\"command\":\"{}rm\"}}", " ".repeat(Ask::MAX_TEXT))));
    assert_eq!(Ask::MAX_TEXT, Ask::describe(&format!("{{\"command\":\"{}rm\"}}", " ".repeat(Ask::MAX_TEXT - 2))).unwrap().len());
    // Reversed text, invisible characters, a lone carriage return and an escape sequence
    assert_eq!("a[U+202E]b[U+200B]c[U+000D]d[U+001B]e\n\tf[U+00A0]g", Ask::visible("a\u{202E}b\u{200B}c\rd\u{1B}e\r\n\tf\u{A0}g"));
    assert_eq!("ü 日本 😀 é[U+E0001][U+3164][U+10FFFF][U+0000]", Ask::visible("ü 日本 😀 é\u{E0001}\u{3164}\u{10FFFF}\0"));
}

#[test]
fn cans_follow_the_conversation() {
    let with = |context, context_size| Session { context, context_size, ..Default::default() }.fullness();
    assert_eq!(None, with(None, Some(200_000)));
    assert_eq!(None, with(Some(-5), None));
    assert_eq!(Some(0.75), with(Some(150_000), None));
    assert_eq!(Some(0.15), with(Some(150_000), Some(1_000_000)));
    assert_eq!(Some(0.3), with(Some(300_000), None));
    assert_eq!(Some(1.0), with(Some(210_000), Some(200_000)));
}

#[test]
fn the_timeline_remembers_what_happened() {
    let d = desk();
    let t = &d.t;
    let mut timeline = Timeline::new();
    let start = t.now();
    d.report(Working, "c", false);
    for _ in 0..10 {
        timeline.note(&t.store.snapshot(), t.now());
        t.clock.add(30 * SECOND);
    }
    d.report(NeedsYou, "c", false);
    timeline.note(&t.store.snapshot(), t.now());
    t.clock.add(60 * SECOND);
    timeline.note(&t.store.snapshot(), t.now());
    let times = |timeline: &Timeline, since| timeline.shares(since).iter().map(|s| (s.worked, s.waited)).collect::<Vec<_>>();
    assert_eq!([(301 * SECOND, 60 * SECOND)], *times(&timeline, start));
    assert_eq!([(102 * SECOND, 60 * SECOND)], *times(&timeline, start + 200 * SECOND), "only what was since then");
    // The app was off for an hour. Nobody knows about that time.
    let mut next = Timeline::new();
    t.clock.add(HOUR);
    next.load(&timeline.save(), t.now());
    next.note(&t.store.snapshot(), t.now());
    assert_eq!([(301 * SECOND, 60 * SECOND)], *times(&next, start));
    next.load("{\"spans\":[null,{}],\"names\":{\"x\":null}}", t.now());
    next.load("nonsense", t.now());
    assert_eq!(1, next.shares(start).len());
    t.clock.add(Timeline::KEEP);
    next.note([], t.now());
    assert!(next.shares(start).is_empty() && next.is_empty());
}

#[test]
fn the_timeline_does_not_grow_without_limit() {
    let mut timeline = Timeline::new();
    let mut now = NOON;
    let mut s = [Arc::new(Session { session_id: "s".into(), last_seen: NOON + 2 * HOUR, ..Default::default() })];
    for i in 0..50_000 {
        now += 100;
        Arc::make_mut(&mut s[0]).status = if i % 2 == 0 { Working } else { NeedsYou };
        timeline.note(&s, now);
    }
    let share = &timeline.shares(0)[0];
    assert!((1_000_000..=2_000_000).contains(&(share.worked + share.waited)), "the last 10,000 to 20,000 spans");
}

#[test]
fn it_says_how_much_more_got_done() {
    let mut timeline = Timeline::new();
    let one = |id: &str, status| Arc::new(Session { session_id: id.into(), status, last_seen: NOON + 10 * MINUTE, ..Default::default() });
    assert!(timeline.cheer(NOON).contains("fresh start"));
    let all = [one("a", Working), one("b", Working), one("c", Working), one("waits", NeedsYou)];
    for minute in 0..=10 {
        timeline.note(&all[..1], NOON + minute * MINUTE);
    }
    let alone = timeline.cheer(NOON + 10 * MINUTE);
    assert!(alone.contains("worked 10 min") && alone.contains("2X"), "{alone}");
    for minute in 11..=20 {
        timeline.note(&all, NOON + minute * MINUTE);
    }
    // One for 20 minutes, and two for 9: 38 in 20.
    let many = timeline.cheer(NOON + 20 * MINUTE);
    assert_eq!("You were 1.9X as productive in the last day! Your Claudes did 38 min of work in only 20 min. That is +90%.", many);
    assert!(timeline.cheer(NOON + 25 * HOUR).contains("fresh start"), "that was the day before");
    // However the day went, there is a gain or no number at all.
    for together in 0..=30 {
        let mut timeline = Timeline::new();
        for second in 0..=60 {
            timeline.note(if second <= together { &all[..2] } else { &all[..1] }, NOON + second * 10 * SECOND);
        }
        let said = timeline.cheer(NOON + 10 * MINUTE);
        assert!(!said.contains("+0%") && !said.contains("-") && !said.contains("1X") && !said.contains("1.0X") && !said.contains("1.1X"), "{said}");
    }
}

#[test]
fn who_worked_longest_comes_first() {
    let mut timeline = Timeline::new();
    let one = |id: &str, status| Arc::new(Session { session_id: id.into(), status, last_seen: NOON, ..Default::default() });
    let all = [one("idle", Finished), one("short", Working), one("long", Working), one("stuck", NeedsYou)];
    for minute in 0..=10 {
        let here = if minute <= 4 { &all[..] } else { &all[2..] };
        timeline.note(here, NOON + minute * MINUTE);
    }
    let shares = timeline.shares(NOON);
    assert_eq!([("long", 10, 0), ("short", 4, 0), ("stuck", 0, 10)], *shares.iter().map(|s| (&*s.key, s.worked / MINUTE, s.waited / MINUTE)).collect::<Vec<_>>());
    assert_eq!(["59 s", "1 min", "2 h", "1 h 5 min"], [59_999, 61_000, 2 * HOUR, HOUR + 5 * MINUTE].map(classroom_core::duration));
}
