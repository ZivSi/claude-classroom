use crate::*;
use classroom_core::envelope::{self, Refusal};
use classroom_core::{mission, text, time};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use SessionStatus::*;

fn ids(session: &Session, now: Time) -> Vec<&str> {
    session.crew_at(now).iter().map(|a| a.id.as_str()).collect()
}

fn agent(id: &str, name: &str, at: Time) -> SubAgent {
    SubAgent { id: id.into(), name: name.into(), at, done: false }
}

fn doc(path: &str, at: Time) -> ReadDoc {
    ReadDoc { path: path.into(), at, agent: String::new(), agent_name: String::new() }
}

impl Test {
    fn by(&self, status: Option<SessionStatus>, agent: &str) -> SessionReport {
        SessionReport { agent: some(agent), account_id: some("me"), ..self.report(status, 0) }
    }
}

#[test]
fn late_agents_do_not_bring_back_an_ended_session() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    t.store.apply(&t.by(None, "x"));
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { ended: true, replaced: true, ..t.by(None, "") });
    t.clock.add(SECOND);
    assert!(!t.store.apply(&t.by(Some(Working), "x")));
    assert!(!t.store.apply(&SessionReport { agent_done: true, ..t.by(None, "x") }));
    assert!(t.store.snapshot().is_empty());
    // The session itself can.
    assert!(t.store.apply(&t.by(Some(Idle), "")));
    t.only();
}

#[test]
fn the_end_of_a_turn_tells_which_agents_go_on() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    for id in ["x", "y"] {
        t.store.apply(&t.by(None, id));
    }
    t.clock.add(SECOND);
    let now = t.now();
    t.store.apply(&SessionReport { running: Some(vec![agent("y", "", now), agent("z", "Explore", now)]), ..t.by(Some(Working), "") });
    assert_eq!(["y", "z"], *ids(&t.only(), now));
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { running: Some(vec![]), ..t.by(Some(Finished), "") });
    assert!(ids(&t.only(), t.now()).is_empty());
    assert_eq!(Finished, t.status());
}

#[test]
fn an_agents_question_stays_open_when_the_turn_ends() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    t.store.apply(&SessionReport { call: some("c"), activity: some("Allow rm?"), ..t.by(Some(NeedsYou), "x") });
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { running: Some(vec![agent("x", "", t.now())]), ..t.by(Some(Working), "") });
    assert_eq!(NeedsYou, t.only().status);
}

#[test]
fn an_answer_on_the_card_lets_it_go_on_at_once() {
    let t = test();
    let ask = |call: &str| SessionReport { call: some(call), activity: some(&format!("Allow {call}?")), rank: 1, ..t.by(Some(NeedsYou), "") };
    t.store.apply(&t.by(Some(Working), ""));
    for call in ["one", "two"] {
        t.clock.add(100);
        t.store.apply(&ask(call));
    }
    let (first, key) = (t.now(), t.only().key().to_owned());
    t.store.answered_there(&key, true, first);
    assert_eq!((NeedsYou, "Allow two?"), (t.only().status, &*t.only().activity), "the older one was answered");
    let beat = SessionReport { beat: true, happened_at: Some(first), questions: Some(t.only().questions.clone()), ..ask("two") };
    t.clock.add(SECOND);
    let read_at = t.now();
    t.clock.add(SECOND);
    t.store.apply(&ask("three"));
    t.store.answered_there(&key, false, read_at);
    assert_eq!((NeedsYou, "Allow three?"), (t.only().status, &*t.only().activity), "it came after the card was read");
    t.store.answered_there(&key, false, t.now());
    assert_eq!((Working, "Thinking"), (t.only().status, &*t.only().activity));
    // Its computer still repeats what it knows until the tool has finished.
    t.clock.add(20 * SECOND);
    t.store.apply(&SessionReport { sent_at: t.now(), ..beat });
    assert_eq!(Working, t.only().status);
    // An error or the end of a turn is nothing that T3 Code asks.
    t.store.apply(&SessionReport { reply: true, call: None, ..ask("") });
    t.store.answered_there(&key, false, t.now());
    assert_eq!(NeedsYou, t.only().status);
}

#[test]
fn tables_keep_their_order_after_a_restart_and_when_an_account_returns() {
    let t = test();
    let from = |account: &str, id: &str| SessionReport { session_id: id.into(), account_id: some(account), ..t.by(Some(Working), "") };
    for (account, id) in [("home", "h1"), ("work", "w1"), ("home", "h2")] {
        t.store.apply(&from(account, id));
        t.store.snapshot();
        t.clock.add(SECOND);
    }
    // Whoever brought the first table leaves, so that the oldest session is now one of another account.
    t.store.apply(&SessionReport { ended: true, ..from("home", "h1") });
    let next = t.another();
    next.apply(&from("new", "n1")); // Reports while the file is still loading
    next.snapshot();
    next.load(&t.store.save());
    next.snapshot();
    assert_eq!(["home", "work", "new"], *next.table_order());

    next.apply(&SessionReport { ended: true, replaced: true, ..from("home", "h2") });
    assert!(next.snapshot().iter().all(|s| s.account_id != "home"));
    t.clock.add(SECOND);
    next.apply(&from("home", "h3"));
    next.snapshot();
    assert_eq!(["home", "work", "new"], *next.table_order());
    next.load(r#"{"savedAt":"2026-01-01T00:00:00Z","sessions":[],"ended":{},"accounts":[null,"work"]}"#);
    assert_eq!(3, next.table_order().len());
}

#[test]
fn a_heartbeat_is_only_told_if_it_changes_somebody() {
    let t = test();
    let told = Arc::new(AtomicUsize::new(0));
    let count = told.clone();
    t.store.on_changed(Box::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    let beat = |more: SessionReport| {
        assert!(t.store.apply(&SessionReport { beat: true, happened_at: Some(NOON), ..more }));
        told.swap(0, Ordering::Relaxed)
    };
    t.store.apply(&t.by(Some(Working), ""));
    assert_eq!([2, 0], [beat(t.beat()), beat(t.beat())], "the report and the first one");
    let hash = t.store.save_with_hash().1;
    t.clock.add(20 * SECOND);
    assert_eq!(0, beat(t.beat()));
    assert_eq!((hash, Some(t.now())), (t.store.save_with_hash().1, t.only().last_beat), "but it counts");
    t.pass(5 * MINUTE);
    assert_eq!(Gone, t.status());
    assert_ne!(hash, t.store.save_with_hash().1);
    assert_eq!(1, beat(t.beat()), "it is back");
    assert_eq!(1, beat(SessionReport { docs: Some(vec![doc("/a/one.md", t.now())]), ..t.beat() }));
    let news = SessionReport { happened_at: Some(t.now()), status: Some(NeedsYou), ..t.beat() };
    assert!(t.store.apply(&news));
    assert_eq!((1, NeedsYou), (told.load(Ordering::Relaxed), t.status()), "the app has missed that");
}

#[test]
fn read_files_are_kept_even_from_late_reports_and_after_a_restart() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    t.clock.add(9 * SECOND);
    t.store.apply(&SessionReport { docs: Some(vec![doc("/a/one.md", t.now())]), ..t.by(Some(Working), "") });
    let early = t.now() - 5 * SECOND;
    let two = ReadDoc { agent: "x".into(), agent_name: "Explore".into(), ..doc("/a/two.md", early) };
    assert!(t.store.apply(&SessionReport { sent_at: early, docs: Some(vec![two, doc("/a/bad.exe", early)]), ..t.by(Some(Working), "x") }));
    t.store.apply(&SessionReport { docs: Some(vec![doc("/a/one.md", t.now() + SECOND)]), ..t.by(Some(Finished), "") });
    let next = t.another();
    next.load(&t.store.save());
    let docs = &next.snapshot()[0].docs;
    assert_eq!([("/a/one.md", ""), ("/a/two.md", "x")], *docs.iter().map(|d| (d.path.as_str(), d.agent.as_str())).collect::<Vec<_>>());
    let many: Vec<ReadDoc> = (0..300).map(|i| doc(&format!("/{i}.md"), t.now())).collect();
    assert_eq!(50, ReadDoc::after(docs, &many).len());
    assert!(matches!(ReadDoc::after(docs, docs), std::borrow::Cow::Borrowed(_)));
}

#[test]
fn an_overtaken_answer_still_closes_the_question() {
    let t = test();
    for agent in ["", "x"] {
        t.store.apply(&t.by(Some(Working), ""));
        t.store.apply(&SessionReport { call: some("c"), activity: some("Allow rm?"), rank: 1, ..t.by(Some(NeedsYou), agent) });
        let answered = t.now() + 5 * SECOND;
        t.clock.add(6 * SECOND);
        t.store.apply(&SessionReport { call: some("d"), ..t.by(Some(Working), "y") });
        assert_eq!(NeedsYou, t.only().status);
        assert!(t.store.apply(&SessionReport { call: some("c"), action_done: true, sent_at: answered, ..t.by(Some(Working), agent) }));
        assert_eq!(Working, t.only().status);
        t.clock.add(SECOND);
    }
}

#[test]
fn late_reports_of_agents_do_not_undo_an_interruption() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    t.store.apply(&t.by(Some(Working), "x"));
    let before = t.now() + SECOND;
    t.clock.add(2 * SECOND);
    t.store.apply(&SessionReport { rank: 2, ..t.by(Some(Idle), "") });
    for id in ["x", "new"] {
        t.store.apply(&SessionReport { sent_at: before, ..t.by(Some(Working), id) });
    }
    assert!(ids(&t.only(), t.now()).is_empty());
    // Whoever goes on afterwards is there again.
    t.clock.add(SECOND);
    t.store.apply(&t.by(Some(Working), "x"));
    assert_eq!(1, ids(&t.only(), t.now()).len());
}

#[test]
fn many_agents_lose_those_who_are_done_first() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    let start = |numbers: std::ops::Range<i32>| assert!(numbers.into_iter().all(|i| t.store.apply(&t.by(None, &format!("a{i}")))));
    start(0..150);
    for i in 100..150 {
        t.store.apply(&SessionReport { sent_at: t.now() + SECOND, agent_done: true, ..t.by(None, &format!("a{i}")) });
    }
    start(150..230);
    assert_eq!(180, ids(&t.only(), t.now()).len());
}

#[test]
fn silent_agents_leave_without_any_report() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    t.store.apply(&t.by(None, "x"));
    t.store.apply(&t.by(Some(Finished), ""));
    assert_eq!(Working, t.status());
    t.clock.add(31 * MINUTE);
    assert!(ids(&t.only(), t.now()).is_empty());
}

#[test]
fn envelope_round_trips_and_rejects_wrong_key_and_tampering() {
    let t = test();
    let key = envelope::parse_key(&envelope::new_key()).unwrap();
    let tokens = Some(TokenTotals { input: 1, output: 2, cache_read: 3, cache_write: 4 });
    let report = SessionReport { tokens, ..t.report(Some(Working), 7) };
    let mut sealed = envelope::seal(&report, &key);
    assert_eq!(Ok(report), envelope::open_report(&sealed, &key));

    assert_eq!(Err(Refusal::NotAReport), envelope::open_report(&sealed, &envelope::parse_key(&envelope::new_key()).unwrap()));
    *sealed.last_mut().unwrap() ^= 1;
    assert_eq!(Err(Refusal::NotAReport), envelope::open_report(&sealed, &key));
    assert_eq!(Err(Refusal::NotAReport), envelope::open_report(&[1, 2, 3], &key));
}

#[test]
fn keys() {
    let key = "0123456789abcdefABCDEF".to_string() + &"0".repeat(42);
    assert_eq!([0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xab, 0xcd, 0xef, 0], envelope::parse_key(&format!(" {key}\r\n")).unwrap()[..12]);
    for bad in ["", &key[1..], &(key.clone() + "0"), &key.replace('a', "g"), &key.replace('a', "ü"), &key.replace('a', "+")] {
        assert_eq!(Err(envelope::BAD_KEY), envelope::parse_key(bad));
    }
    assert_ne!(envelope::new_key(), envelope::new_key());
}

#[test]
fn missing_fields_keep_their_value() {
    let t = test();
    t.store.apply(&SessionReport { task: some("Do it"), account_id: some("a"), account_name: some("Work"), ..t.report(Some(Working), 0) });
    t.apply(Some(Finished), SECOND);
    let s = t.only();
    assert_eq!(("Do it", "Work", Finished), (s.task.as_str(), s.account_name.as_str(), s.status));
}

#[test]
fn project_name_survives_a_cd() {
    let t = test();
    t.store.apply(&SessionReport { folder: some("/home/me/shop"), ..t.report(None, 0) });
    assert_eq!("/home/me/shop", t.only().working_dir());
    t.store.apply(&SessionReport { folder: some("/home/me/shop/src"), cwd: some("/home/me/shop/src"), ..t.report(None, SECOND) });
    assert_eq!(("shop", "/home/me/shop/src"), (t.only().project(), t.only().working_dir()), "the card says where Claude is now");
    for (folder, name) in [("", "session"), ("/", "session"), ("x", "x"), (r"C:\a\b\\", "b"), (r"/a/ü\", "ü")] {
        assert_eq!(name, Session { folder: folder.into(), ..Default::default() }.project());
    }
}

#[test]
fn older_reports_are_ignored() {
    let t = test();
    t.apply(Some(Finished), 2 * SECOND);
    assert!(!t.apply(Some(Working), SECOND));
    assert_eq!(Finished, t.only().status);
}

#[test]
fn ended_session_stays_away_unless_it_is_resumed() {
    let t = test();
    t.apply(Some(Working), 0);
    t.store.apply(&SessionReport { ended: true, ..t.report(None, 5 * SECOND) });
    t.apply(Some(Working), 4 * SECOND);
    assert_eq!(Gone, t.status());
    t.apply(Some(Idle), 6 * SECOND);
    assert_eq!(Idle, t.only().status);
}

#[test]
fn status_ages() {
    let t = test();
    t.apply(Some(Working), 0);
    assert_eq!(Working, t.only().status_at(t.now() + 14 * MINUTE));
    assert_eq!(Quiet, t.only().status_at(t.now() + 16 * MINUTE));
    t.apply(Some(NeedsYou), SECOND);
    assert_eq!(NeedsYou, t.only().status_at(t.now() + 5 * HOUR));
    t.clock.add(25 * HOUR);
    assert!(t.store.snapshot().is_empty());
}

#[test]
fn status_change_is_raised_once() {
    let t = test();
    let changes = Arc::new(Mutex::new(Vec::new()));
    let (list, store) = (changes.clone(), Arc::downgrade(&t.store));
    // A listener may use the store.
    t.store.on_status_changed(Box::new(move |change| {
        store.upgrade().unwrap().look();
        list.lock().unwrap().push(change.before);
    }));
    t.apply(Some(Working), 0);
    t.apply(Some(NeedsYou), SECOND);
    t.apply(Some(NeedsYou), 2 * SECOND);
    assert_eq!([None, Some(Working)], **changes.lock().unwrap());
}

#[test]
fn sessions_survive_a_restart_and_damaged_files_do_not_crash() {
    let t = test();
    t.store.apply(&SessionReport { folder: some(r"C:\code\shop\"), ..t.report(Some(NeedsYou), 0) });
    let other = t.another();
    other.load("not json");
    other.load(&t.store.save());
    assert_eq!("shop", other.snapshot()[0].project());
    assert_eq!(*t.only(), *other.snapshot()[0]);
}

#[test]
fn short_actions_stay_readable_and_long_ones_end_at_once() {
    let t = test();
    let start = t.now();
    t.store.apply(&SessionReport { action: some("find"), ..t.report(Some(Working), 0) });
    assert_eq!("find", t.only().action_at(start + 5 * MINUTE)); // Still running
    t.store.apply(&SessionReport { action: some("find"), action_done: true, ..t.report(None, SECOND) });
    assert_eq!("find", t.only().action_at(start + 3 * SECOND));
    assert_eq!("", t.only().action_at(start + 5 * SECOND));
    // Only the end arrived: show it anyway.
    t.clock.add(60 * SECOND);
    t.store.apply(&SessionReport { action: some("cd"), action_done: true, ..t.report(None, 0) });
    assert_eq!("cd", t.only().action_at(start + 63 * SECOND));
    t.store.apply(&SessionReport { action: some(""), ..t.report(None, SECOND) });
    assert_eq!("", t.only().action_at(start + 61 * SECOND));
}

#[test]
fn clock_limit_and_text_cleaning() {
    let t = test();
    assert!(t.store.is_clock_acceptable(&t.report(None, 599 * SECOND)));
    assert!(!t.store.is_clock_acceptable(&t.report(None, -601 * SECOND)));
    t.store.apply(&SessionReport { task: Some(format!("a\nb{}", "x".repeat(5000))), ..t.report(None, 0) });
    assert!(t.only().task.starts_with("a b"));
    assert_eq!(300, t.only().task.chars().count());
}

#[test]
fn texts_are_never_cut_inside_a_character() {
    assert_eq!("ab", text::clean("  ab\n", 5));
    assert_eq!("abcde", text::clean("abcde", 5));
    assert_eq!("abcd…", text::clean("abcdef", 5));
    assert_eq!("abc…", text::clean("abc😀f", 5)); // The half that fits is left out, too.
    assert_eq!("abc😀", text::clean("abc😀", 5));
    assert_eq!("abcd…", text::clean("abcd😀", 5));
    assert_eq!("abcd…", text::clean("abcde😀", 5));
    assert_eq!("abcd", text::clean(" abcd😀", 5));
    assert_eq!("", text::clean("\u{0}\u{85}\u{a0}", 5));
    assert_eq!(("a", ""), (text::head("a😀", 2), text::head("😀", 1)));
    assert_eq!(3, text::len("a😀"));
}

#[test]
fn ended_session_is_a_ghost_until_its_time_is_up_or_it_is_removed() {
    let t = test();
    t.apply(Some(Working), 0);
    t.store.apply(&SessionReport { ended: true, ..t.report(None, SECOND) });
    t.pass(9 * MINUTE);
    assert_eq!(Gone, t.status());
    t.pass(90 * SECOND);
    assert!(t.store.snapshot().is_empty());

    t.store.set_ghosts_stay_for(None);
    t.store.apply(&SessionReport { session_id: "s2".into(), ..t.report(Some(Working), 0) });
    t.store.apply(&SessionReport { session_id: "s2".into(), ended: true, ..t.report(None, SECOND) });
    t.pass(300 * MINUTE);
    t.store.remove(t.only().key());
    assert!(t.store.snapshot().is_empty());
}

#[test]
fn clear_leaves_no_ghost_and_ghosts_are_not_saved() {
    let t = test();
    t.apply(Some(Finished), 0);
    t.store.apply(&SessionReport { ended: true, replaced: true, ..t.report(None, SECOND) });
    assert!(t.store.snapshot().is_empty());
    for (id, status) in [("s2", Working), ("s3", Finished)] {
        t.store.apply(&SessionReport { session_id: id.into(), ..t.report(Some(status), 0) });
        t.store.apply(&SessionReport { session_id: id.into(), ended: true, ..t.report(None, SECOND) });
    }
    let other = t.another();
    other.load(&t.store.save());
    let look = other.look();
    assert_eq!(1, look.sofa.len(), "after /clear there is nothing left to see");
    assert_eq!(("s3", 1), (look.tables[0].key(), look.tables.len()), "the person has not seen this one");
}

#[test]
fn finished_tasks_go_to_the_sofa_when_the_person_sends_them() {
    let t = test();
    let at = |store: &SessionStore| (store.look().tables.len(), store.look().sofa.len(), store.look().kept.len());
    t.apply(Some(Working), 0);
    t.store.dismiss("s1");
    t.apply(Some(Finished), 0);
    assert_eq!((1, 0, 0), at(&t.store), "only who has finished can be sent away");
    // It stays for as long as it takes: silent, lost, closed, and after a restart.
    t.store.apply(&t.beat());
    t.pass(30 * HOUR);
    assert_eq!(((1, 0, 0), Finished), (at(&t.store), t.status()));
    t.store.apply(&SessionReport { ended: true, ..t.report(None, 30 * HOUR) });
    t.pass(30 * HOUR);
    assert_eq!(((1, 0, 0), Finished), (at(&t.store), t.status()));
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!((1, 0, 0), at(&other));
    other.dismiss("s1");
    assert_eq!((0, 1, 0), at(&other));
    let third = t.another();
    third.load(&other.save());
    assert_eq!((0, 1, 0), at(&third), "it has been seen, also after a restart");
}

#[test]
fn whoever_was_sent_to_the_sofa_comes_back_to_work_and_waits_again() {
    let t = test();
    t.apply(Some(Finished), 0);
    t.store.dismiss("s1");
    let look = t.store.look();
    assert_eq!((0, 1, 1), (look.tables.len(), look.sofa.len(), look.kept.len()));
    t.pass(26 * HOUR);
    let look = t.store.look();
    assert_eq!((0, 1, 0), (look.tables.len(), look.sofa.len(), look.kept.len()));
    // It goes on, and is not on the sofa any more.
    t.apply(Some(Working), 0);
    let look = t.store.look();
    assert_eq!((1, 0), (look.tables.len(), look.sofa.len()));
    t.apply(Some(Finished), 0);
    let look = t.store.look();
    assert_eq!((1, 0), (look.tables.len(), look.sofa.len()), "this is another task");
}

#[test]
fn silence_makes_a_ghost_only_after_heartbeats_and_the_next_one_returns_it_unchanged() {
    let t = test();
    t.apply(Some(NeedsYou), 0);
    t.pass(5 * MINUTE);
    assert_eq!(NeedsYou, t.status());
    t.store.apply(&t.beat());
    t.pass(3 * MINUTE);
    assert_eq!(Gone, t.status());
    t.pass(12 * MINUTE);
    assert!(t.store.snapshot().is_empty());
    t.store.apply(&t.beat());
    assert_eq!(NeedsYou, t.status());
}

#[test]
fn sleep_of_this_computer_or_a_restart_makes_no_ghosts() {
    let t = test();
    t.apply(Some(NeedsYou), 0);
    t.store.apply(&t.beat());
    let saved = t.store.save();
    t.clock.add(8 * HOUR);
    assert_eq!(NeedsYou, t.status());

    let restarted = t.another();
    restarted.load(&saved);
    assert_eq!(NeedsYou, restarted.snapshot()[0].status_at(t.now()));
}

#[test]
fn heartbeat_shows_an_unknown_session_but_not_an_ended_or_removed_one() {
    let t = test();
    t.store.apply(&SessionReport { folder: some("/x/shop"), ..t.beat() });
    assert_eq!(("shop", Idle), (t.only().project(), t.only().status));
    t.store.remove("s1");
    t.store.apply(&t.beat());
    assert!(t.store.snapshot().is_empty());
    t.apply(Some(Working), SECOND);
    assert_eq!(Working, t.only().status);
}

#[test]
fn question_stays_while_others_work() {
    let t = test();
    let by = |status, seconds, agent: &str, call: &str, action_done| {
        t.store.apply(&SessionReport { agent: some(agent), call: some(call), action_done, ..t.report(Some(status), seconds * SECOND) })
    };
    by(NeedsYou, 0, "", "bash1", false);
    by(Working, 1, "sub", "read1", false);
    by(Working, 2, "", "read2", true);
    assert_eq!(NeedsYou, t.only().status);
    by(Working, 3, "", "bash1", true);
    assert_eq!(Working, t.only().status);
}

#[test]
fn late_prompt_still_names_the_task() {
    let t = test();
    t.store.apply(&SessionReport { action: some("ls"), ..t.report(Some(Working), SECOND) });
    t.store.apply(&SessionReport { task: some("Fix it"), action: some(""), ..t.report(Some(Working), 0) });
    assert_eq!(("Fix it", "ls"), (t.only().task.as_str(), t.only().action.as_str()));
}

#[test]
fn corrected_clock_does_not_freeze_a_session() {
    let t = test();
    t.apply(Some(NeedsYou), 300 * SECOND);
    t.apply(Some(Working), 0);
    assert_eq!(Working, t.only().status);
}

#[test]
fn reports_from_the_same_moment_go_by_rank() {
    let t = test();
    t.store.apply(&SessionReport { rank: 1, ..t.report(Some(NeedsYou), 0) });
    t.apply(Some(Working), 4);
    assert_eq!(NeedsYou, t.only().status);
}

#[test]
fn resent_end_only_counts_if_nothing_happened_since() {
    let t = test();
    t.apply(Some(Working), 0);
    t.clock.add(HOUR);
    let resent = SessionReport { ended: true, happened_at: Some(t.now() - 50 * MINUTE), ..t.report(None, 0) };
    t.store.apply(&resent);
    assert_eq!(Gone, t.status());
    t.apply(Some(Working), 0);
    t.store.apply(&resent);
    assert_eq!(Working, t.status());
}

#[test]
fn renamed_computer_keeps_one_session() {
    let t = test();
    t.apply(Some(Working), 0);
    t.store.apply(&SessionReport { machine: "NEW".into(), ..t.report(Some(Working), SECOND) });
    assert_eq!("NEW", t.only().machine);
}

#[test]
fn damaged_saved_sessions_are_skipped() {
    let t = test();
    for text in ["[null]", "{}", "", "[{}]", "null", "[", "{\"sessions\":[null,{}],\"completed\":[null],\"ended\":{\"x\":null}}"] {
        t.store.load(text);
    }
    assert!(t.store.snapshot().is_empty());
}

#[test]
fn heartbeat_repairs_a_missed_report_but_changes_nothing_else() {
    let t = test();
    t.apply(Some(Working), SECOND);
    t.store.apply(&SessionReport { status: Some(Idle), happened_at: Some(t.now()), ..t.beat() });
    assert_eq!(Working, t.only().status);
    t.clock.add(3 * SECOND);
    t.store.apply(&SessionReport { status: Some(Finished), happened_at: Some(t.now() - SECOND), ..t.beat() });
    assert_eq!(Finished, t.only().status);
}

#[test]
fn missions_have_two_words() {
    for (goal, words) in [
        ("Please fix the login page!", "Fix login"),
        ("can you do it", "Can you"),
        ("", "shop"),
        ("?! ... --", "shop"),
        ("élan \"vital\"", "Élan vital"),
        ("ßa b2", "ßa b2"),
        ("src/internationalization.rs now", "Src/internation…"),
        ("abcdefghijklmn😀xyz", "Abcdefghijklmn…"),
    ] {
        assert_eq!(words, mission::in_two_words(&Session { goal: goal.into(), folder: "/x/shop".into(), ..Default::default() }));
    }
}

#[test]
fn links_to_t3_code_hold_nothing_but_two_ids() {
    let t = test();
    let link = |environment: &str, thread: &str| {
        Session { t3_environment: some(environment), t3_thread: some(thread), ..Default::default() }.t3_link()
    };
    assert_eq!(some("t3code://threads/env-1/a_B~9"), link("env-1", "a_B~9"));
    assert_eq!(some("t3code://threads/%2E%2E%2F/x%3Fprompt%3Drm%20%2Drf".replace("%2D", "-").as_str()), link("../", "x?prompt=rm -rf"));
    assert_eq!(some("t3code://threads/a%2Fb%5Cc%3A%23%25%26/%C3%BC%F0%9F%98%80"), link("a/b\\c:#%&", "ü😀"));
    let long = "x".repeat(200);
    assert_eq!(Some(format!("t3code://threads/{long}/y")), link(&long, "y"));
    for bad in ["", ".", "..", "a\nb", "a\0", "\u{85}", &"x".repeat(201), &"😀".repeat(101)] {
        assert_eq!((None, None), (link(bad, "x"), link("x", bad)), "{bad:?}");
    }
    assert_eq!(None, Session { t3_thread: some("x"), ..Default::default() }.t3_link());

    // The next reports without the ids, and bad ones, leave them. They are saved.
    t.store.apply(&SessionReport { t3_environment: some("e"), t3_thread: some("a/b"), ..t.report(Some(Working), 0) });
    t.apply(Some(Finished), SECOND);
    t.store.apply(&SessionReport { t3_environment: some(""), t3_thread: Some("x".repeat(999)), ..t.report(Some(Idle), 2 * SECOND) });
    let other = t.another();
    other.load(&t.store.save());
    assert_eq!(some("t3code://threads/e/a%2Fb"), other.snapshot()[0].t3_link());
}

#[test]
fn times_are_written_and_read() {
    assert_eq!("2026-01-01T12:00:00+00:00", time::format(NOON));
    assert_eq!("2026-01-01T12:00:00.12+00:00", time::format(NOON + 120));
    assert_eq!("2026-01-01T12:00:00.1+00:00", time::format(NOON + 100));
    assert_eq!("2026-01-01T11:59:59.999+00:00", time::format(NOON - 1));
    assert_eq!("0001-01-01T00:00:00+00:00", time::format(i64::MIN));
    assert_eq!("9999-12-31T23:59:59.999+00:00", time::format(i64::MAX));
    for good in ["2026-01-01T12:00:00Z", "2026-01-01T12:00", "2026-01-01T12:00:00.0009999Z", "2026-01-01T14:30:00.000+02:30", "2025-12-31T23:00:00-13:00"] {
        assert_eq!(Some(NOON), time::parse(good), "{good}");
    }
    assert_eq!(Some(NOON + 123), time::parse("2026-01-01T12:00:00.1234567+00:00"));
    let bad = "|x|2026|2026-02-29|2026-13-01|2026-00-01|2026-01-00|2026-01-01T|2026-01-01T24:00|2026-01-01T12:60|2026-01-01T12:00:00.Z|2026-01-01T12:00:00z\
        |2026-01-01T12:00:00+|2026-01-01T12:00:00+99:00|0000-01-01|+026-01-01|2026-01-01T12:00:00Zx|0001-01-01T00:00:00+01:00|2026-01-01T1é:00";
    for bad in bad.split('|') {
        assert_eq!(None, time::parse(bad), "{bad}");
    }
    let mut at = time::MIN;
    while at <= time::MAX {
        let d = time::utc(at);
        assert_eq!(Some(at), time::from_parts(d.year, d.month, d.day, d.hour, d.minute, d.second, d.ms));
        assert_eq!(Some(at), time::parse(&time::format(at)));
        at += 11 * DAY + 7 * HOUR + 1234;
    }
    let d = time::utc(NOON);
    assert_eq!(("Thursday", "January", 1, 12), (time::WEEKDAYS[d.weekday as usize], time::MONTHS[d.month as usize - 1], d.day, d.hour));
    for at in [i64::MIN, time::MIN, 0, NOON, time::MAX, i64::MAX] {
        assert!(time::local_offset(at).abs() <= DAY);
        time::local(at);
    }
}

#[test]
fn goodbyes_are_forgotten_although_the_app_restarts_every_day() {
    let t = test();
    t.apply(Some(SessionStatus::Working), 0);
    t.store.apply(&SessionReport { ended: true, ..t.report(None, 1000) });
    let mut saved = t.store.save();
    for day in 1..=4 {
        // On for 13 hours, and off for the night, which does not count.
        t.clock.add(11 * HOUR);
        let next = t.another();
        next.load(&saved);
        t.clock.add(13 * HOUR);
        saved = next.save();
        assert_eq!(next.sizes().1, usize::from(day < 4), "day {day}");
    }
}

#[test]
fn no_more_rest_than_there_are_places() {
    let t = test();
    for i in 0..MAX_RESTING + 4 {
        let report = |status, ended| SessionReport { session_id: format!("r{i:02}"), ended, ..t.report(status, 0) };
        t.store.apply(&report(Some(SessionStatus::Finished), false));
        // Some are closed, and the others stay open.
        if i % 2 == 0 {
            t.clock.add(SECOND);
            t.store.apply(&SessionReport { sent_at: t.now(), ..report(None, true) });
        }
        t.clock.add(SECOND);
    }
    assert_eq!(MAX_RESTING + 4, t.store.look().tables.len());
    (0..MAX_RESTING + 4).for_each(|i| drop(t.store.dismiss(&format!("r{i:02}"))));
    let look = t.store.look();
    let names = |all: &[Arc<Session>]| all.iter().map(|s| s.session_id.clone()).collect::<Vec<_>>();
    let latest: Vec<String> = (4..MAX_RESTING + 4).rev().map(|i| format!("r{i:02}")).collect();
    assert_eq!((names(&look.sofa), look.tables.len()), (latest, 0));
    // Who has no place on the sofa keeps no chair either.
    assert_eq!(look.kept.len(), MAX_RESTING / 2);
    assert!(look.kept.iter().all(|k| look.sofa.iter().any(|s| s.key() == k.key())));
}

#[test]
fn a_cleared_sofa_is_empty_although_more_were_sent_there() {
    let t = test();
    for i in 0..MAX_RESTING + 4 {
        t.store.apply(&SessionReport { session_id: format!("r{i:02}"), ..t.report(Some(SessionStatus::Finished), i as i64) });
        t.store.dismiss(&format!("r{i:02}"));
    }
    assert_eq!(MAX_RESTING, t.store.look().sofa.len());
    t.store.clear_sofa();
    assert!(t.store.look().sofa.is_empty());
}

#[test]
fn a_session_that_an_error_stopped_waits_until_it_goes_on() {
    let t = test();
    t.store.apply(&t.by(Some(Working), ""));
    t.clock.add(SECOND);
    let error = "API Error: 529 Overloaded";
    t.store.apply(&SessionReport { activity: some("Stopped: server error"), error: some(error), rank: 2, ..t.by(Some(NeedsYou), "") });
    assert_eq!((Failed, Some(error)), (t.status(), t.only().failure()));
    // Without a terminal, the session closes at once. It must not leave like a ghost.
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { ended: true, rank: 3, ..t.by(None, "") });
    t.clock.add(HOUR);
    assert_eq!((Failed, Some(error)), (t.status(), t.only().failure()));
    // Also after a restart of the app.
    let again = test();
    again.clock.add(t.now() - again.now());
    again.store.load(&t.store.save());
    assert_eq!((Failed, Some(error)), (again.status(), again.only().failure()));
    for t in [&t, &again] {
        t.store.apply(&SessionReport { task: some("Continue"), rank: 2, ..t.by(Some(Working), "") });
        assert_eq!((Working, None), (t.status(), t.only().failure()));
    }
    // One that nobody wants any more leaves after a day, or when the person removes it.
    for by_hand in [false, true] {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { error: some("x"), ..t.by(Some(NeedsYou), "") });
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { ended: true, ..t.by(None, "") });
        if by_hand {
            t.store.remove(t.only().key());
        } else {
            t.clock.add(25 * HOUR);
        }
        assert!(t.store.snapshot().is_empty(), "{by_hand}");
    }
}

#[test]
fn a_question_at_the_end_of_a_turn_waits_for_a_prompt() {
    for (reason, status) in [(None, NeedsYou), (Some(Finished), Finished)] {
        let t = test();
        t.store.apply(&t.by(Some(Working), ""));
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { activity: some("Red or blue?"), action: some("question"), reply: true, rank: 2, ..t.by(Some(NeedsYou), "") });
        assert_eq!((NeedsYou, "Red or blue?"), (t.status(), t.only().activity.as_str()));
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { ended: true, status: reason, rank: 3, ..t.by(None, "") });
        if status == NeedsYou {
            // T3 Code closes a session that nobody uses. The question is still there.
            t.clock.add(HOUR);
            assert_eq!((NeedsYou, "Red or blue?"), (t.status(), t.only().activity.as_str()));
            t.store.apply(&SessionReport { task: some("Red"), rank: 2, ..t.by(Some(Working), "") });
            assert_eq!(Working, t.status());
        } else {
            t.clock.add(2 * MINUTE);
            let look = t.store.look();
            assert_eq!((1, 0), (look.tables.len(), look.sofa.len()), "it is done and waits to be sent to the sofa");
        }
    }
}

#[test]
fn an_answer_that_claude_offered_is_no_new_task() {
    let offers = |answers: &[&str]| SessionReport { reply: true, answers: Some(answers.iter().map(|a| (*a).to_owned()).collect()), ..SessionReport::default() };
    for (words, task) in [("Remove the old files now", "Repair the login"), ("Remove the new files now", "Remove the new files now")] {
        let t = test();
        t.store.apply(&SessionReport { task: some("Repair the login"), ..t.by(Some(Working), "") });
        t.clock.add(SECOND);
        let asks = SessionReport { activity: some("Remove them?"), action: some("question"), ..t.by(Some(NeedsYou), "") };
        let offer = offers(&["Remove the old files now", "\u{202e} ", "Third"]);
        t.store.apply(&SessionReport { reply: offer.reply, answers: offer.answers, ..asks });
        assert_eq!(["Remove the old files now"], *t.only().answers, "at most two, and none that nobody can see");
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { task: some(words), ..t.by(Some(Working), "") });
        assert_eq!((task, 0), (t.only().task.as_str(), t.only().answers.len()));
    }
}

/// A session of T3 Code in its own thread, maybe started by that of another one.
fn in_t3(t: &Test, id: &str, status: SessionStatus, parent: Option<&str>) -> SessionReport {
    SessionReport {
        session_id: id.into(), t3_environment: some("env"), t3_thread: Some(format!("thread:{id}")), t3_parent: parent.map(|p| format!("thread:{p}")),
        t3_title: parent.map(|_| format!("Check {id}")), folder: some("/x/shop"), ..t.by(Some(status), "")
    }
}

#[test]
fn going_on_after_a_restart_is_no_new_task() {
    let t = test();
    let long = "Continue where you left off. Your last turn was cut short, so a command may still be running.";
    for (prompt, task) in [("Fix the login", "Fix the login"), (long, "Fix the login"), ("Continue where you left off.", "Fix the login"), ("Now the menu", "Now the menu")] {
        t.clock.add(SECOND);
        t.store.apply(&SessionReport { task: some(prompt), ..t.by(Some(Working), "") });
        assert_eq!(task, t.only().task);
    }
    // Whoever hears of it only now has nothing better.
    let t = test();
    t.store.apply(&SessionReport { task: some(long), ..t.by(Some(Working), "") });
    assert_eq!("Continue where you left off", t.only().task);
}

#[test]
fn a_short_answer_is_no_new_task() {
    let long = "Forget the page. Please write a small program that sorts all my photos by year, and put it on the desktop.";
    let order = "Now please add a contact page";
    let all = [
        (true, "Blue", "Paint the page"),
        (true, "Yes, add it", "Paint the page"),
        (true, order, order),
        (true, long, long),
        (false, "Blue", "Blue"),
    ];
    for (reply, prompt, task) in all {
        let t = test();
        let say = |report: SessionReport| {
            t.clock.add(SECOND);
            t.store.apply(&SessionReport { sent_at: t.by(None, "").sent_at, ..report });
        };
        say(SessionReport { task: some("Paint the page"), ..t.by(Some(Working), "") });
        let status = if reply { NeedsYou } else { Finished };
        say(SessionReport { reply, activity: some("Red or blue?"), ..t.by(Some(status), "") });
        say(SessionReport { task: some(prompt), ..t.by(Some(Working), "") });
        assert_eq!((Working, task), (t.status(), &*t.only().task));
    }
    // The same for its tip while it works.
    let t = test();
    for (tip, prompt, task) in [(None, "Paint the page", "Paint the page"), (Some("Tell me the colour."), "Make it blue", "Paint the page"), (None, "Fix the menu", "Fix the menu")] {
        t.clock.add(SECOND);
        if tip.is_some() {
            t.store.apply(&SessionReport { tip: tip.map(Into::into), ..t.by(Some(Working), "") });
            t.clock.add(SECOND);
        }
        t.store.apply(&SessionReport { task: some(prompt), ..t.by(Some(Working), "") });
        assert_eq!(task, t.only().task);
    }
}

#[test]
fn t3_code_keeps_a_question_when_it_starts_again() {
    for (call, thread, wanted) in [("AskUserQuestion", true, NeedsYou), ("AskUserQuestion", false, Gone), ("Bash", true, Gone)] {
        let t = test();
        let say = |report: SessionReport| {
            t.clock.add(SECOND);
            let base = in_t3(&t, "a", report.status.unwrap_or(Working), None);
            t.store.apply(&SessionReport { status: report.status, t3_thread: base.t3_thread.filter(|_| thread), session_id: base.session_id, sent_at: base.sent_at, ..report });
        };
        say(t.by(Some(Working), ""));
        say(SessionReport { call: some(call), activity: some("Asked you a question"), action: some("question"), ..t.by(Some(NeedsYou), "") });
        assert_eq!(NeedsYou, t.status());
        say(SessionReport { ended: true, ..t.by(None, "") });
        assert_eq!(wanted, t.status(), "{call} {thread}");
        if wanted == NeedsYou {
            // Also after a restart of the helper. The answer comes as a prompt.
            let again = SessionStore::new(t.clock.clone());
            again.load(&t.store.save());
            assert_eq!((1, "Asked you a question"), (again.look().tables.len(), again.look().tables[0].activity.as_str()));
            say(SessionReport { task: some("Blue"), ..t.by(Some(Working), "") });
            assert_eq!(Working, t.status());
        }
    }
}

#[test]
fn agents_of_t3_code_sit_with_the_session_that_started_them() {
    let t = test();
    let told = Arc::new(Mutex::new(Vec::new()));
    let log = told.clone();
    t.store.on_status_changed(Box::new(move |c| log.lock().unwrap().push((c.session.key().to_owned(), c.session.status))));
    let go = |id: &str, status, parent: Option<&str>| {
        t.clock.add(SECOND);
        t.store.apply(&in_t3(&t, id, status, parent));
        let look = t.store.look();
        let names = |all: &[Arc<Session>]| all.iter().map(|s| s.key().to_owned()).collect::<Vec<_>>().join(" ");
        let crew = look.tables.first().map_or(Vec::new(), |s| s.crew_at(t.clock.now()).iter().map(|a| a.name.clone()).collect());
        (names(&look.tables), names(&look.sofa), crew.join(" "), look.tables.first().map(|s| s.status_at(t.clock.now())))
    };
    go("boss", Working, None);
    go("a", Working, Some("boss"));
    assert_eq!(("boss".into(), String::new(), "Check a Check b".into(), Some(Working)), go("b", Working, Some("boss")));
    // Its turn is over, but it hears from them later. An agent of an agent belongs to the same table place.
    go("boss", Finished, None);
    assert_eq!(("boss".into(), String::new(), "Check a Check b Check c".into(), Some(Working)), go("c", Working, Some("a")));
    // What an agent asks at the end is for the session that started it.
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { reply: true, ..in_t3(&t, "c", NeedsYou, Some("a")) });
    assert_eq!("Check a Check b", go("a", Working, Some("boss")).2);
    assert_eq!(Some(NeedsYou), go("b", NeedsYou, Some("boss")).3, "a permission is for the person");
    go("b", Working, Some("boss"));
    go("a", Finished, Some("boss"));
    assert_eq!(("boss".into(), String::new(), String::new(), Some(Finished)), go("b", Finished, Some("boss")));
    let told: Vec<_> = told.lock().unwrap().iter().filter(|c| c.1 != Working).cloned().collect();
    assert_eq!(vec![("b".to_owned(), NeedsYou)], told, "nobody hears that an agent is done");
}

#[test]
fn a_closed_session_returns_to_the_table_while_its_agents_work() {
    let t = test();
    t.store.apply(&in_t3(&t, "boss", Finished, None));
    t.clock.add(SECOND);
    t.store.apply(&in_t3(&t, "a", Working, Some("boss")));
    t.store.apply(&SessionReport { ended: true, replaced: true, ..in_t3(&t, "boss", Finished, None) });
    let look = t.store.look();
    assert_eq!((1, 0, 1), (look.tables.len(), look.sofa.len(), look.helpers.len()));
    assert_eq!(Working, look.tables[0].status_at(t.clock.now()));
    // Without the one who started it, an agent is somebody like all others.
    t.store.remove("boss");
    assert_eq!("a", t.store.look().tables[0].key());
}

#[test]
fn whoever_is_settled_or_archived_is_away_until_it_works_again() {
    let t = test();
    let set = |id: &str, hidden: bool| t.store.apply(&SessionReport { session_id: id.into(), hidden: Some(hidden), if_working: true, sent_at: t.clock.now(), ..Default::default() });
    let count = || (t.store.look().tables.len(), t.store.look().sofa.len());
    t.store.apply(&in_t3(&t, "x", Finished, None));
    set("x", true);
    set("nobody", true);
    assert_eq!((0, 0), count());
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { ended: true, ..in_t3(&t, "x", Finished, None) });
    assert_eq!((0, 0), count(), "T3 Code closes it");
    let next = SessionStore::new(t.clock.clone());
    next.load(&t.store.save());
    assert_eq!(0, next.look().sofa.len(), "also after a restart");
    set("x", false);
    assert_eq!((1, 0), count(), "brought back");
    set("x", true);
    t.clock.add(SECOND);
    t.store.apply(&in_t3(&t, "x", Working, None));
    assert_eq!((1, 0), count(), "it works again");
    // Settled while it was open: T3 Code closes it, and its goodbye says both.
    t.clock.add(SECOND);
    t.store.apply(&in_t3(&t, "x", Finished, None));
    t.store.apply(&SessionReport { ended: true, hidden: Some(true), ..in_t3(&t, "x", Finished, None) });
    assert_eq!((0, 0), count());
}

#[test]
fn whoever_is_sent_to_the_sofa_rests_there_until_its_thread_is_brought_back() {
    let t = test();
    let set = |hidden: bool, archived: bool| t.store.apply(&SessionReport { session_id: "x".into(), hidden: Some(hidden), archived, if_working: true, sent_at: t.clock.now(), ..Default::default() });
    let count = || (t.store.look().tables.len(), t.store.look().sofa.len());
    t.store.apply(&in_t3(&t, "x", Working, None));
    assert!(t.store.dismiss("x").is_none(), "not in the middle of its work");
    t.clock.add(SECOND);
    t.store.apply(&in_t3(&t, "x", Finished, None));
    assert_eq!(Some("thread:x"), t.store.dismiss("x").and_then(|s| s.t3_thread.clone()).as_deref());
    assert!(t.store.dismiss("x").is_none(), "only once");
    set(true, false);
    assert_eq!((0, 1), count(), "settled, and on the sofa");
    set(false, false);
    assert_eq!((1, 0), count(), "back at its table");
    // Brought back before anybody has told that it was settled.
    t.store.dismiss("x");
    set(false, false);
    assert_eq!((1, 0), count());
    // The person brings it back here.
    t.store.dismiss("x");
    set(true, false);
    assert_eq!(Some("thread:x"), t.store.bring_back("x").and_then(|s| s.t3_thread.clone()).as_deref());
    assert_eq!((1, 0), count());
    assert!(t.store.bring_back("x").is_none() && t.store.bring_back("nobody").is_none(), "it is there already");
    set(false, false);
    assert_eq!((1, 0), count(), "T3 Code tells it later");
    // T3 Code closes it, its ghost leaves, and the app starts again.
    t.store.dismiss("x");
    t.clock.add(SECOND);
    t.store.apply(&SessionReport { ended: true, hidden: Some(true), ..in_t3(&t, "x", Finished, None) });
    assert_eq!((0, 1), count());
    t.clock.add(HOUR);
    assert_eq!((0, 1), count());
    let next = SessionStore::new(t.clock.clone());
    next.load(&t.store.save());
    assert_eq!((0, 1), (next.look().tables.len(), next.look().sofa.len()));
    assert!(next.bring_back("x").is_some());
    t.clock.add(HOUR);
    assert_eq!((1, 0), (next.look().tables.len(), next.look().sofa.len()), "also when it is closed");
    set(false, false);
    assert_eq!((1, 0), count());
    t.clock.add(HOUR);
    assert_eq!((1, 0), count(), "and it stays there");
    // An archived one is nowhere, as if it had been archived at the table.
    t.store.dismiss("x");
    set(true, false);
    set(true, true);
    assert_eq!((0, 0), count());
    set(false, false);
    assert_eq!((1, 0), count());
}

#[test]
fn a_question_by_the_way_is_answered_on_the_card_of_who_was_asked() {
    use classroom_core::Aside;
    let t = test();
    t.store.apply(&in_t3(&t, "x", Working, None));
    let side = |status, said: &str| SessionReport {
        t3_thread: Some("classroom-btw-1".into()), task: Some(format!("Before that: By the way: no\n{}", Aside::prompt("Which port?"))),
        said: Some(said.into()), ..in_t3(&t, "side", status, Some("x"))
    };
    let aside = || t.store.look().tables[0].aside.clone().unwrap();
    assert!(t.store.look().tables[0].aside.is_none());
    t.clock.add(SECOND);
    t.store.apply(&side(Working, "Let me see"));
    assert_eq!(Aside { question: "Which port?".into(), answer: String::new(), busy: true }, aside());
    assert_eq!(0, t.store.look().helpers.len(), "it is no helper either");
    t.clock.add(SECOND);
    t.store.apply(&side(Finished, "4242"));
    assert_eq!(("4242", false), (&*aside().answer, aside().busy));
    let look = t.store.look();
    assert_eq!((1, 0, 0), (look.tables.len(), look.sofa.len(), look.helpers.len()), "it is nobody of its own");
    // The one who was asked has left, and the side chat does not take its place.
    t.store.remove("x");
    assert_eq!((0, 0), (t.store.look().tables.len(), t.store.look().sofa.len()));
}

#[test]
fn a_chat_has_the_name_that_it_has_in_t3_code() {
    let t = test();
    t.store.apply(&in_t3(&t, "x", Working, None));
    let name = || t.store.look().tables[0].name().to_owned();
    assert_eq!("shop", name());
    let call = |title: &str| t.store.apply(&SessionReport { session_id: "x".into(), t3_title: Some(title.into()), if_working: true, sent_at: t.clock.now(), ..Default::default() });
    call("New thread");
    assert_eq!("shop", name(), "that is no name yet");
    call("Fix the login page");
    assert_eq!("Fix the login page", name());
    t.store.rename("x", "Login");
    assert_eq!("Login", name());
}

#[test]
fn a_name_stays_for_ever() {
    let t = test();
    t.store.apply(&in_t3(&t, "x", Working, None));
    assert_eq!("shop", t.store.look().tables[0].name());
    t.store.rename("x", "  Rosie\n");
    assert_eq!("Rosie", t.store.look().tables[0].name());
    t.store.remove("x");
    let next = SessionStore::new(t.clock.clone());
    next.load(&t.store.save());
    t.clock.add(SECOND);
    next.apply(&in_t3(&t, "x", Working, None));
    assert_eq!("Rosie", next.look().tables[0].name(), "it left, the app restarted, and it came back");
    next.rename("x", "");
    assert_eq!("shop", next.look().tables[0].name());
}

#[test]
fn a_file_of_a_newer_version_does_not_cost_everything() {
    let t = test();
    t.apply(Some(Working), 0);
    t.store.rename("s1", "Rosie");
    let mut timeline = Timeline::new();
    timeline.note(&t.store.snapshot(), t.now());
    t.clock.add(MINUTE);
    timeline.note(&t.store.snapshot(), t.now());
    // It knows one more status and one more kind of time.
    let saved = t.store.save().replacen("\"sessions\":[", r#""sessions":[{"sessionId":"new","status":"Dancing"},"#, 1);
    let line = timeline.save().replacen("\"spans\":[", r#""spans":[{"key":"s1","kind":"Dancing"},"#, 1);
    assert!(saved.contains("Dancing") && line.contains("Dancing"));
    let again = t.another();
    again.load(&saved);
    let all = again.snapshot();
    assert_eq!(vec![("s1", "Rosie")], all.iter().map(|s| (s.key(), s.name())).collect::<Vec<_>>());
    let mut later = Timeline::new();
    later.load(&line, t.now());
    assert_eq!(MINUTE, later.shares(NOON)[0].worked);
}

#[test]
fn nobody_stays_for_ever_after_the_clock_was_wrong() {
    // Some computers start with a clock that is years ahead, until the network corrects it.
    for restart in [false, true] {
        let mut t = test();
        t.clock.add(400 * DAY);
        t.store = Arc::new(t.another());
        for id in ["works", "rests", "closed"] {
            let status = if id == "works" { Working } else { Finished };
            t.store.apply(&SessionReport { session_id: id.into(), ..t.report(Some(status), 0) });
            t.store.dismiss(id);
        }
        t.store.apply(&SessionReport { session_id: "closed".into(), ended: true, ..t.report(None, SECOND) });
        t.store.snapshot();
        let saved = t.store.save();
        t.clock.add(-400 * DAY);
        if restart {
            t.store = Arc::new(t.another());
            t.store.load(&saved);
        }
        t.pass(20 * MINUTE);
        let look = t.store.look();
        assert_eq!((1, 2), (look.tables.len(), look.sofa.len()), "{restart}");
        assert_eq!(Quiet, look.tables[0].status_at(t.now()), "{restart}: nothing was heard for long");
        t.clock.add(8 * DAY);
        t.store.look();
        assert_eq!((0, 0, 0, 0), t.store.sizes(), "{restart}");
    }
}

/// `claude --print` ends its turn and itself at nearly the same moment, and the hook of the goodbye has less to do.
#[test]
fn a_goodbye_that_is_quicker_than_the_end_of_the_turn_leaves_no_ghost() {
    let turn = |t: &Test, status, ms| SessionReport { agent: some(""), rank: 2, said: some("All done."), ..t.report(Some(status), ms) };
    let bye = |t: &Test| SessionReport { ended: true, rank: 3, ..t.report(None, 40) };
    for (reply, expected) in [(false, Finished), (true, NeedsYou)] {
        let t = test();
        t.apply(Some(Working), -9000);
        t.store.apply(&bye(&t));
        assert_eq!(Gone, t.status());
        let end = SessionReport { reply, ..turn(&t, if reply { NeedsYou } else { Finished }, 0) };
        assert!(t.store.apply(&end));
        assert_eq!((expected, reply, "All done."), (t.status(), t.only().waits_for_reply(), t.only().said.as_str()));
        assert!(t.only().waits_closed() && !t.store.apply(&end), "once");
        assert!(!t.apply(Some(Working), 20), "a step that comes later still does not bring it back");
        t.pass(20 * MINUTE);
        assert_eq!(expected, t.status());
    }
    // Who was stopped before has not finished.
    let t = test();
    t.apply(Some(Working), -9000);
    t.apply(Some(Idle), -100);
    t.store.apply(&bye(&t));
    assert!(!t.store.apply(&turn(&t, Finished, -200)));
    assert_eq!(Gone, t.status());
}

#[test]
fn who_finished_and_left_while_the_app_was_off_is_no_ghost() {
    for (status, replaced) in [(Finished, false), (Working, false), (Finished, true)] {
        let t = test();
        t.apply(Some(Working), 0);
        t.clock.add(MINUTE);
        // As the watcher repeats it.
        let happened_at = Some(t.now() - 30 * SECOND);
        let bye = SessionReport { ended: true, replaced, rank: 3, happened_at, questions: Some(vec![]), ..t.report(Some(status), 0) };
        t.store.apply(&bye);
        if replaced {
            assert_eq!(1, t.store.look().sofa.len());
        } else {
            assert_eq!(if status == Working { Gone } else { Finished }, t.status());
        }
    }
}

/// The app answers as soon as it has the port, and reads its file a moment later.
#[test]
fn what_was_saved_is_not_lost_when_somebody_reports_before_it_is_read() {
    let t = test();
    let prompt = SessionReport { task: some("Fix the login"), folder: some("/shop"), account_id: some("me"), ..t.report(Some(Working), 0) };
    t.store.apply(&prompt);
    t.store.apply(&SessionReport { docs: Some(vec![doc("/a.md", t.now())]), ..t.report(Some(Working), 10) });
    t.store.rename("s1", "Rosie");
    let done = SessionReport { session_id: "s2".into(), ..t.report(Some(Finished), 0) };
    t.store.apply(&done);
    t.store.dismiss("s2");
    let (saved, seen) = (t.store.save(), t.store.snapshot()[0].first_seen);
    t.clock.add(MINUTE);
    let new = t.another();
    new.apply(&SessionReport { folder: some("/shop/web"), action: some("ls"), ..t.report(Some(Working), 0) });
    // Nothing new, only that it is still there.
    new.apply(&SessionReport { beat: true, happened_at: Some(done.sent_at), sent_at: t.now(), ..done });
    new.load(&saved);
    let all = new.snapshot();
    let s = all.iter().find(|s| s.key() == "s1").unwrap();
    assert_eq!(("Rosie", "Fix the login", "Fix the login"), (s.name(), &*s.goal, &*s.task));
    assert_eq!(("/shop", "me", "ls"), (&*s.folder, &*s.account_id, &*s.action));
    assert_eq!((1, seen, t.now()), (s.docs.len(), s.first_seen, s.last_sent_at));
    assert_eq!(["s2"], *new.look().sofa.iter().map(|s| s.key()).collect::<Vec<_>>(), "it stays on the sofa");
}

#[test]
fn large_numbers_are_short() {
    let small = [(999, "999"), (999_949, "999.9K"), (999_950, "1M"), (12_345_678, "12.35M")];
    let large = [(999_994_999, "999.99M"), (999_995_000, "1B"), (3_456_000_000, "3.46B")];
    for (number, short) in small.into_iter().chain(large) {
        assert_eq!(short, classroom_core::text::short_number(number));
    }
}
