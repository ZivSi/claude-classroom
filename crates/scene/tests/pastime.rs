//! Phone calls and the whiteboard.

#[path = "../examples/common/mod.rs"]
mod common;

use classroom_core::{Session, SessionStatus, Time, MINUTE};
use classroom_gfx::{Point, Size};
use classroom_scene::scene_view::SceneEvent;
use common::{People, Screen};
use std::collections::HashSet;
use std::sync::Arc;

fn open(people: &People) -> Screen {
    let mut screen = Screen::new(people, 700, 450, 0.5);
    screen.view.skip_ahead();
    screen.frame(50);
    screen
}

fn wait(screen: &mut Screen, ms: i64) {
    for _ in 0..ms / 50 {
        screen.frame(50);
    }
}

/// Changes one of them, and everybody has just reported.
fn change(screen: &mut Screen, people: &mut People, key: &str, how: impl Fn(&mut Session)) {
    let now: Time = screen.start + screen.ticks;
    for session in &mut people.tables {
        let mut new = (**session).clone();
        (new.last_seen, new.last_sent_at) = (now, now);
        if new.key() == key {
            how(&mut new);
        }
        *session = Arc::new(new);
    }
    screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
}

fn callers(screen: &Screen) -> Vec<String> {
    screen.view.callers().into_iter().map(str::to_owned).collect()
}

fn writer(screen: &Screen) -> Option<(String, bool)> {
    screen.view.writer().map(|(key, writes)| (key.to_owned(), writes))
}

/// Until somebody writes.
fn send(screen: &mut Screen) -> String {
    screen.view.write_now();
    for _ in 0..1200 {
        screen.frame(50);
        if let Some((key, true)) = writer(screen) {
            return key;
        }
    }
    panic!("nobody came to the board");
}

/// Every way in which somebody has something better to do.
const CHANGES: [fn(&mut Session); 5] = [
    |s| s.status = SessionStatus::NeedsYou,
    |s| s.status = SessionStatus::Finished,
    |s| s.status = SessionStatus::Failed,
    |s| s.status = SessionStatus::Idle,
    TESTS,
];
const TESTS: fn(&mut Session) = |s| s.testing_until = Time::MAX;

#[test]
fn two_who_only_work_and_are_no_neighbours_talk_and_go_on() {
    for start in 0..6 {
        let mut people = common::people(22, 3);
        let mut screen = open(&people);
        screen.start += start * 3 * MINUTE;
        change(&mut screen, &mut people, "", |_| {});
        screen.view.call_now();
        let (mut both, mut time) = (HashSet::new(), 0);
        for _ in 0..500 {
            screen.frame(50);
            let now = callers(&screen);
            assert!(now.len() <= 2);
            time += i32::from(!now.is_empty()) * 50;
            both.extend(now);
        }
        assert_eq!(both.len(), 2, "one call");
        assert!((9_000..18_000).contains(&time), "{time}");
        assert!(callers(&screen).is_empty());
        for key in &both {
            let session = people.tables.iter().find(|s| s.key() == key).expect("they are in the room");
            assert!(session.status == SessionStatus::Working && session.agents.is_empty(), "{key}");
        }
    }
}

/// When it is time for both at once. Whoever is called has no phone in sight yet.
#[test]
fn nobody_goes_to_the_board_who_is_just_being_called() {
    let mut people = common::people(12, 3);
    for session in &mut people.tables {
        let mut new = (**session).clone();
        new.status = if ["crowd-0", "crowd-9"].contains(&&*new.session_id) { SessionStatus::Working } else { SessionStatus::Idle };
        *session = Arc::new(new);
    }
    // Each start has another one whose turn it is.
    for start in 0..8 {
        let mut screen = open(&people);
        screen.start += start * 4 * MINUTE;
        change(&mut screen, &mut people, "", |_| {});
        screen.view.call_now();
        screen.view.write_now();
        wait(&mut screen, 5000);
        assert_eq!((callers(&screen).len(), writer(&screen)), (2, None));
    }
}

#[test]
fn both_hang_up_when_one_has_something_else_to_do() {
    for (i, how) in CHANGES[..4].iter().enumerate() {
        let mut people = common::people(16, 3);
        let mut screen = open(&people);
        screen.view.call_now();
        wait(&mut screen, 5000);
        let both = callers(&screen);
        assert_eq!(both.len(), 2);
        change(&mut screen, &mut people, &both[i % 2], how);
        screen.frame(50);
        assert_eq!(callers(&screen), [both[1 - i % 2].clone()], "it lets go at once");
        wait(&mut screen, 1000);
        assert!(callers(&screen).is_empty());
    }
}

/// The phone goes down first, and then comes the laboratory. After that, nobody calls them and they do not go to the board.
#[test]
fn whoever_begins_to_test_hangs_up_and_puts_the_coat_on() {
    for (i, ms) in [1500, 5000].into_iter().enumerate() {
        let mut people = common::people(16, 3);
        let mut screen = open(&people);
        screen.view.call_now();
        wait(&mut screen, ms);
        let both = callers(&screen);
        assert_eq!(both.len(), 2);
        change(&mut screen, &mut people, &both[i], TESTS);
        for _ in 0..30 {
            screen.frame(50);
            assert!(callers(&screen).iter().all(|key| !screen.view.testers().contains(&key.as_str())));
        }
        assert!(callers(&screen).is_empty());
        assert_eq!(screen.view.testers(), [both[i].as_str()]);
        for _ in 0..10 {
            screen.view.call_now();
            screen.view.write_now();
            for _ in 0..100 {
                screen.frame(50);
                assert!(!callers(&screen).contains(&both[i]) && writer(&screen).is_none_or(|w| w.0 != both[i]));
            }
        }
    }
}

#[test]
fn whoever_begins_to_test_at_the_board_puts_the_coat_on_at_the_table() {
    let mut people = common::people(12, 3);
    let mut screen = open(&people);
    let key = send(&mut screen);
    change(&mut screen, &mut people, &key, TESTS);
    let mut time = 0;
    loop {
        screen.frame(50);
        if writer(&screen).is_none() {
            break;
        }
        time += 50;
        assert!(screen.view.testers().is_empty() && writer(&screen) == Some((key.clone(), false)) && time < 20_000);
    }
    assert!(time > 1000, "it walks");
    wait(&mut screen, 1000);
    assert_eq!(screen.view.testers(), [key.as_str()]);
}

/// The person looks at whoever has the light, and that one waves.
#[test]
fn whoever_comes_into_the_light_hangs_up() {
    let people = common::people(16, 3);
    let mut screen = open(&people);
    screen.view.call_now();
    wait(&mut screen, 5000);
    let both = callers(&screen);
    (screen.view.selected_key, screen.view.teacher) = (Some(both[1].clone()), Some("Look at this one.".into()));
    wait(&mut screen, 200);
    assert_eq!(callers(&screen), [both[0].clone()]);
}

#[test]
fn a_call_ends_when_somebody_leaves_the_room() {
    let mut people = common::people(16, 3);
    let mut screen = open(&people);
    screen.view.call_now();
    wait(&mut screen, 5000);
    let both = callers(&screen);
    people.tables.retain(|s| s.key() != both[0]);
    screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
    wait(&mut screen, 1200);
    assert!(callers(&screen).is_empty());
}

#[test]
fn nobody_calls_or_writes_in_a_room_without_plain_work() {
    let mut people = common::people(16, 3);
    for (i, session) in people.tables.iter_mut().enumerate() {
        let mut new = (**session).clone();
        new.status = SessionStatus::Working;
        CHANGES[i % CHANGES.len()](&mut new);
        *session = Arc::new(new);
    }
    let mut screen = open(&people);
    screen.view.call_now();
    screen.view.write_now();
    for _ in 0..100 {
        screen.frame(50);
        assert!(callers(&screen).is_empty() && writer(&screen).is_none());
    }
}

#[test]
fn now_and_then_and_the_same_in_every_window() {
    let mut people = common::people(12, 3);
    let mut screens = [open(&people), Screen::new(&people, 900, 300, 0.5)];
    screens.iter_mut().for_each(|s| s.view.set_pastimes(true));
    screens[1].start = screens[0].start;
    screens[1].ticks = screens[0].ticks;
    // For each window: when it began, and who.
    let mut calls = [Vec::new(), Vec::new()];
    let mut visits = [Vec::new(), Vec::new()];
    let mut last = [(true, true); 2];
    for second in 0..90 * MINUTE / 1000 {
        if second % 60 == 0 {
            change(&mut screens[0], &mut people, "", |_| {});
            screens[1].view.set_sessions(&people.tables, &people.sofa, &people.kept);
        }
        for (i, screen) in screens.iter_mut().enumerate() {
            screen.frame(1000);
            let (call, visit) = (callers(screen), writer(screen));
            // The one who is called picks up a bit later.
            if call.len() == 2 && !last[i].0 {
                calls[i].push((second, call.clone()));
            }
            if let (Some((key, _)), false) = (&visit, last[i].1) {
                visits[i].push((second, vec![key.clone()]));
            }
            last[i] = (call.len() == 2 || last[i].0 && !call.is_empty(), visit.is_some());
        }
    }
    // One window may wait a moment longer until somebody has a hand free, or somebody is not back yet.
    let same = |all: &[Vec<(i64, Vec<String>)>; 2]| all[0].iter().filter(|a| all[1].iter().any(|b| a.1 == b.1 && (a.0 - b.0).abs() <= 11)).count();
    assert!(same(&calls) * 10 >= calls[0].len() * 8 && same(&visits) * 10 >= visits[0].len() * 8, "{} {}", same(&calls), same(&visits));
    let [calls, visits] = [calls, visits].map(|all| all[0].iter().map(|a| a.0).collect::<Vec<_>>());
    let gaps = |all: &[i64]| all.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    // Now and then nobody has a hand free, and one is left out.
    let fits = |gaps: Vec<i64>, every: i64| gaps.iter().all(|g| *g >= every - 72) && gaps.iter().filter(|g| **g > every + 82).count() <= 2;
    assert!(fits(gaps(&calls), 180), "{:?}", gaps(&calls));
    assert!(fits(gaps(&visits), 240), "{:?}", gaps(&visits));
    assert!((25..=31).contains(&calls.len()) && (19..=24).contains(&visits.len()), "{} {}", calls.len(), visits.len());
}

#[test]
fn somebody_writes_for_a_while_and_comes_back() {
    let people = common::people(12, 3);
    let mut screen = open(&people);
    let empty = screen.pixels.clone();
    let key = send(&mut screen);
    assert_eq!(people.tables.iter().find(|s| s.key() == key).map(|s| s.status), Some(SessionStatus::Working));
    // Only one at a time.
    screen.view.write_now();
    let mut time = 0;
    while writer(&screen) == Some((key.clone(), true)) {
        screen.frame(50);
        time += 50;
        assert!(time < 30_000);
    }
    assert!((12_000..24_000).contains(&time), "{time}");
    assert_eq!(writer(&screen), Some((key.clone(), false)), "on the way back");
    let mut next = None;
    for _ in 0..600 {
        screen.frame(50);
        next = writer(&screen).filter(|w| w.0 != key).or(next);
        if next.is_some() {
            break;
        }
    }
    assert!(next.is_some() || writer(&screen).is_some(), "now it is the turn of the next one");
    assert_ne!(empty, screen.pixels);
}

#[test]
fn whoever_has_something_else_to_do_comes_back_at_once() {
    for how in CHANGES {
        for writes in [false, true] {
            let mut people = common::people(12, 3);
            let mut screen = open(&people);
            let key = if writes {
                send(&mut screen)
            } else {
                screen.view.write_now();
                wait(&mut screen, 2500);
                writer(&screen).expect("on the way").0
            };
            wait(&mut screen, 500);
            change(&mut screen, &mut people, &key, how);
            screen.frame(50);
            screen.frame(50);
            assert_eq!(writer(&screen), Some((key.clone(), false)));
            wait(&mut screen, 9000);
            assert_eq!(writer(&screen), None, "it sits again");
            assert!(screen.view.has(&key));
        }
    }
}

#[test]
fn whoever_leaves_the_room_leaves_the_board_free() {
    let mut people = common::people(12, 3);
    let mut screen = open(&people);
    let key = send(&mut screen);
    people.tables.retain(|s| s.key() != key);
    screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
    screen.frame(50);
    assert_eq!(writer(&screen), None);
    assert_ne!(send(&mut screen), key);
}

#[test]
fn the_board_moves_with_the_room_and_whoever_writes_goes_there() {
    let mut people = common::people(12, 3);
    let mut screen = open(&people);
    let key = send(&mut screen);
    for (width, height) in [(500.0, 900.0), (1400.0, 500.0), (90.0, 60.0), (1400.0, 900.0)] {
        screen.view.resize(Size::new(width, height), 0.5);
        wait(&mut screen, 1000);
        assert!(writer(&screen).is_none_or(|w| w.0 == key));
    }
    // If all the tables have moved, they sit again.
    let key = if writer(&screen).is_some() { key } else { send(&mut screen) };
    let more = common::people(26, 3).tables;
    people.tables.extend(more.into_iter().skip(12));
    screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
    wait(&mut screen, 500);
    assert!(writer(&screen).is_none_or(|w| w.0 == key));
    screen.view.skip_ahead();
    wait(&mut screen, 100);
    assert!(people.tables.iter().all(|s| screen.view.has(s.key())));
}

/// What a click at any place in the window does, for the first place where it is that.
fn click(screen: &mut Screen, is_it: impl Fn(&SceneEvent) -> bool) -> bool {
    (0..200 * 130).map(|i| Point::new((i % 200 * 7) as f64, (i / 200 * 7) as f64)).any(|at| {
        screen.later(451); // Never a double-click
        screen.ticks -= 451;
        screen.view.pointer_pressed(at, false, false);
        screen.view.pointer_released(at, false).as_ref().is_some_and(&is_it)
    })
}

#[test]
fn whoever_goes_to_the_board_or_writes_stops_and_looks_while_the_card_is_open() {
    let people = common::people(1, 0);
    for writes in [false, true] {
        let mut screen = open(&people);
        screen.view.write_now();
        let key = if writes { send(&mut screen) } else { wait(&mut screen, 2500); writer(&screen).expect("on the way").0 };
        // On all of it: its empty chair is also one of these places.
        let clicks = std::cell::Cell::new(0);
        click(&mut screen, |e| {
            clicks.set(clicks.get() + i32::from(matches!(e, SceneEvent::SessionClicked(Some(s), _) if s.key() == key)));
            false
        });
        assert!(clicks.get() > 0);
        screen.view.selected_key = Some(key.clone());
        wait(&mut screen, 1000);
        let there = screen.view.walker_at(&key).expect("it is on its feet");
        wait(&mut screen, 60_000);
        assert_eq!((Some(there), Some((key.clone(), writes))), (screen.view.walker_at(&key), writer(&screen)));
        screen.view.selected_key = None;
        wait(&mut screen, 60_000);
        assert_eq!(writer(&screen), None, "it went on and is back");
    }
}

#[test]
fn the_cross_of_whoever_comes_back_from_the_board_works() {
    let mut people = common::people(12, 3);
    let mut screen = open(&people);
    let key = send(&mut screen);
    let done = screen.start + screen.ticks;
    change(&mut screen, &mut people, &key, |s| (s.status, s.completed_at) = (SessionStatus::Finished, Some(done)));
    wait(&mut screen, 300);
    assert_eq!(writer(&screen), Some((key.clone(), false)));
    assert!(click(&mut screen, |e| matches!(e, SceneEvent::RemoveClicked(s) if s.key() == key)));
}

/// Settled in T3 Code while it writes, or its × pressed on the way back.
#[test]
fn whoever_goes_to_the_sofa_from_the_board_does_not_leap_to_the_chair_first() {
    for back in [false, true] {
        let mut people = common::people(12, 3);
        let mut screen = open(&people);
        screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
        let key = send(&mut screen);
        if back {
            change(&mut screen, &mut people, &key, CHANGES[1]);
            wait(&mut screen, 300);
        }
        let i = people.tables.iter().position(|s| s.key() == key).expect("it is here");
        let mut done = (*people.tables.remove(i)).clone();
        (done.status, done.completed_at) = (SessionStatus::Finished, Some(screen.start + screen.ticks));
        people.sofa.insert(0, Arc::new(done.clone()));
        people.kept.push(Arc::new(done));
        let before = screen.view.walker_at(&key).expect("it is on its feet");
        screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
        screen.frame(50);
        let after = screen.view.walker_at(&key).expect("it goes to the sofa");
        assert!(before.distance(after) < 40.0, "{before:?} {after:?}");
    }
}
