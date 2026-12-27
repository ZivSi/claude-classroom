//! Finished tasks go to the sofa, and everybody finds a way there.

#[path = "../examples/common/mod.rs"]
mod common;

use classroom_core::{mission, time, FakeClock, Session, SessionReport, SessionStatus, SessionStore, DAY, HOUR, MINUTE, SECOND};
use classroom_gfx::{Point, Rect, Size};
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::iso::{p3, Camera};
use classroom_scene::lounge::{distance, Lounge, PLACES, SPOTS};
use classroom_scene::path_finder;
use classroom_scene::place::Place;
use common::Screen;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

struct Room {
    clock: Arc<FakeClock>,
    store: SessionStore,
}

impl Room {
    fn new() -> Room {
        let clock = Arc::new(FakeClock::new(time::parse("2026-01-01T12:00:00Z").unwrap()));
        Room { store: SessionStore::new(clock.clone()), clock }
    }

    fn report(&self, id: &str, status: SessionStatus, task: Option<&str>, ended: bool) {
        use classroom_core::Clock;
        self.store.apply(&SessionReport {
            sent_at: self.clock.now(),
            machine: "PC".into(),
            session_id: id.into(),
            account_id: Some("me".into()),
            account_name: Some("Me".into()),
            folder: Some("/code/shop".into()),
            status: Some(status),
            task: task.map(Into::into),
            ended,
            ..Default::default()
        });
    }

    /// How many are at the tables, on the sofa, and how many chairs are kept.
    fn look(&self) -> (usize, usize, usize) {
        let look = self.store.look();
        (look.tables.len(), look.sofa.len(), look.kept.len())
    }
}

use SessionStatus::{Finished, Idle, Working};

#[test]
fn goes_to_the_sofa_when_it_is_sent_and_keeps_its_chair() {
    let room = Room::new();
    room.report("a", Working, Some("Fix it"), false);
    room.report("a", Finished, None, false);
    room.clock.add(59 * MINUTE);
    assert_eq!((1, 0, 0), room.look());
    room.store.dismiss("a");
    assert_eq!((0, 1, 1), room.look());
    room.report("a", Working, None, false);
    assert_eq!((1, 0, 0), room.look());
}

#[test]
fn the_next_day_the_chair_is_given_up() {
    let room = Room::new();
    room.report("a", Working, None, false);
    room.report("a", Finished, None, false);
    room.store.dismiss("a");
    room.clock.add(13 * HOUR);
    room.report("a", Idle, None, false);
    assert_eq!((0, 1, 0), room.look());
}

#[test]
fn only_unfinished_work_becomes_a_ghost() {
    let room = Room::new();
    room.report("done", Working, None, false);
    room.report("done", Finished, None, false);
    room.report("lost", Working, None, false);
    room.clock.add(5 * SECOND);
    room.report("done", Finished, None, true);
    room.report("lost", Working, None, true);
    assert_eq!((2, 0), (room.look().0, room.look().1));
    room.store.dismiss("done");
    room.store.dismiss("lost");
    assert_eq!((1, 1), (room.look().0, room.look().1));
    assert_eq!("lost", room.store.look().tables[0].session_id);
    assert_eq!("done", room.store.look().sofa[0].session_id);
}

#[test]
fn finished_tasks_survive_a_restart_and_leave_after_a_week() {
    let room = Room::new();
    room.report("a", Working, Some("Build the login page"), false);
    room.report("a", Finished, None, false);
    room.report("a", Finished, None, true);
    room.store.dismiss("a");
    room.clock.add(20 * HOUR);
    let next = SessionStore::new(room.clock.clone());
    next.load(&room.store.save());
    let sofa = next.look().sofa;
    assert_eq!(1, sofa.len());
    assert_eq!("Build login", mission::in_two_words(&sofa[0]));
    room.clock.add(SessionStore::REST_FOR);
    assert!(next.look().sofa.is_empty());
}

#[test]
fn removing_from_the_sofa_removes_for_good() {
    let room = Room::new();
    room.report("a", Working, None, false);
    room.report("a", Finished, None, false);
    room.store.dismiss("a");
    room.store.remove(room.store.look().sofa[0].key());
    assert_eq!(0, room.look().1);
}

#[test]
fn the_mission_stays_the_first_prompt() {
    let room = Room::new();
    room.report("a", Working, Some("Please make the cart work on phones"), false);
    room.clock.add(SECOND);
    room.report("a", Working, Some("Now fix the footer"), false);
    let all = room.store.snapshot();
    assert_eq!(1, all.len());
    assert_eq!("Now fix the footer", all[0].task);
    assert_eq!("Make cart", mission::in_two_words(&all[0]));
}

#[test]
fn any_prompt_becomes_at_most_two_words() {
    for (prompt, expected) in [
        ("hi", "Hi"),
        ("can you do it?", "Can you"),
        ("fix #12 in `SyncJob.cs`!", "Fix 12"),
        ("  ...  ", "shop"),
        ("", "shop"),
        ("Übersetze die Anleitung", "Übersetze die"),
        ("修复登录页面", "修复登录页面"),
    ] {
        let room = Room::new();
        room.report("a", Working, Some(prompt), false);
        assert_eq!(expected, mission::in_two_words(&room.store.snapshot()[0]), "{prompt}");
    }
}

fn someone(i: usize) -> Arc<Session> {
    Arc::new(Session { machine: "PC".into(), session_id: format!("s{i}"), account_id: "me".into(), status: Finished, completed_at: Some(5 * DAY), ..Default::default() })
}

type Guests = Vec<Arc<Session>>;

/// Everybody on the way there has arrived, and whoever moves over has done so.
fn invite(lounge: &mut Lounge, all: &[Arc<Session>], time: f64) -> usize {
    let new = lounge.invite(all, time, false, &[], &mut |s, _| Rc::new(Figure::create(FigureTheme::Robots, s.key()))).len();
    lounge.grow(5.0);
    lounge.advance(time + 9.0);
    new
}

fn places(lounge: &Lounge, all: &[Arc<Session>]) -> Vec<usize> {
    all.iter().filter_map(|s| lounge.spot_of(s.key())).collect()
}

/// All on places of their own, the latest nearest to the tables.
fn is_in_order(places: &[usize], behind: bool) -> bool {
    places.windows(2).all(|p| distance(behind, p[0]) < distance(behind, p[1]))
}

#[test]
fn whoever_finished_first_is_furthest_away_and_nobody_moves_without_need() {
    for behind in [false, true] {
        let mut lounge = Lounge::new();
        lounge.rearrange(behind);
        let mut all = Guests::new();
        for i in 0..PLACES {
            let before = places(&lounge, &all);
            all.insert(0, someone(i));
            assert_eq!(1, invite(&mut lounge, &all, i as f64 * 10.0));
            let now = places(&lounge, &all);
            assert_eq!(before, now[1..], "somebody got up for guest {i}");
            assert_eq!(i + 1, lounge.sleepers().count());
            assert!(is_in_order(&now, behind), "{now:?}");
            assert!(i >= 9 || now.iter().all(|spot| *spot < 9), "the first corner is enough for {}", i + 1);
        }
        // From now on, the first one has to go for each newcomer, and all others move over.
        for i in PLACES..PLACES + 5 {
            all.insert(0, someone(i));
            assert_eq!(1, invite(&mut lounge, &all, i as f64 * 10.0));
            assert_eq!(None, lounge.spot_of(all[PLACES].key()));
            assert!(is_in_order(&places(&lounge, &all), behind));
            assert_eq!(PLACES, lounge.sleepers().count());
        }
        // A free place in the middle: only those who came later move over, and not further than to it.
        all.truncate(PLACES);
        all.remove(10);
        let before = places(&lounge, &all);
        invite(&mut lounge, &all, 900.0);
        assert_eq!(before, places(&lounge, &all));
        all.insert(0, someone(99));
        invite(&mut lounge, &all, 910.0);
        assert_eq!(before[10..], places(&lounge, &all)[11..]);
        assert!(is_in_order(&places(&lounge, &all), behind));
        // With only a few left, the first corner is enough again.
        all.truncate(5);
        invite(&mut lounge, &all, 920.0);
        invite(&mut lounge, &all, 930.0);
        let now = places(&lounge, &all);
        assert!(is_in_order(&now, behind) && now.iter().all(|spot| *spot < 9), "{now:?}");
        assert!(lounge.corner_at(SPOTS[12].approach).is_none());
        assert_eq!(0, invite(&mut lounge, &[], 940.0));
        assert_eq!(0, lounge.sleepers().count());
    }
}

#[test]
fn a_full_lounge_is_there_at_once_at_the_start() {
    let mut lounge = Lounge::new();
    let all: Guests = (0..30).map(someone).collect();
    assert_eq!(PLACES, lounge.invite(&all, 100.0, true, &[], &mut |s, _| Rc::new(Figure::create(FigureTheme::Robots, s.key()))).len());
    assert_eq!(PLACES, lounge.sleepers().count());
    assert!(!lounge.is_moving() && !lounge.grow(0.05));
    assert!(is_in_order(&places(&lounge, &all), false));
}

/// Number 21: the oldest fades away, and only then the others move over. Nobody is lost, and nobody can be clicked who is gone.
#[test]
fn with_one_too_many_the_oldest_fades_away_before_the_others_move_over() {
    let mut lounge = Lounge::new();
    let mut all: Guests = (0..PLACES).rev().map(someone).collect();
    let mut figure = |s: &Session, _: &str| Rc::new(Figure::create(FigureTheme::Robots, s.key()));
    lounge.invite(&all, 10.0, true, &[], &mut figure);
    all.insert(0, someone(PLACES));
    let oldest = all[PLACES].key().to_owned();
    all.truncate(PLACES);
    let new = lounge.invite(&all, 20.0, false, &[], &mut figure);
    assert_eq!(1, new.len());
    lounge.expect(new[0].0.key());
    assert!(lounge.is_moving() && lounge.sleepers().count() == PLACES - 1);
    lounge.advance(20.3);
    assert!(lounge.sleepers().count() == PLACES - 1 && lounge.sleepers().all(|s| s.0 != oldest), "somebody moves already");
    lounge.advance(lounge.free_at() + 0.01);
    assert!(!lounge.is_moving());
    lounge.land(new[0].0.key(), 40.0);
    lounge.advance(40.0);
    let spots: HashSet<usize> = lounge.sleepers().map(|s| s.1).collect();
    assert_eq!((PLACES, true), (spots.len(), is_in_order(&places(&lounge, &all), false)));
    // All leave at once: they fade, and then nothing moves any more.
    lounge.invite(&[], 50.0, false, &[], &mut figure);
    assert!(lounge.is_moving() && lounge.sleepers().count() == 0);
    lounge.advance(51.0);
    assert!(!lounge.is_moving());
}

/// In a full lounge, from many sides: a click on a name or on somebody hits that one, and in the unturned room no name is over another.
#[test]
fn in_a_full_lounge_every_click_hits_the_right_one() {
    let all: Guests = (0..36).map(someone).collect();
    let mut lounge = Lounge::new();
    lounge.invite(&all, 10.0, true, &[], &mut |s, _| Rc::new(Figure::create(FigureTheme::Robots, s.key())));
    let hit = |camera: Camera, at: Point, labels: bool| lounge.hit(camera, at, 0, labels).map(|s| s.key().to_owned());
    for step in 0..24 {
        let camera = Camera::new(step as f64 * 0.262);
        for (key, spot) in lounge.sleepers() {
            let at = lounge.middle_of(camera, key).unwrap();
            // Whoever lies behind the back of the sofa has only a name to click.
            let found = hit(camera, at, false);
            assert!(found.as_deref() == Some(key) || SPOTS[spot].head.is_some() && step > 0, "{key} at step {step}: {found:?}");
        }
    }
    let mut taken = Vec::new();
    lounge.taken(Camera::new(0.0), 0, &mut taken);
    let tags: Vec<Rect> = taken.into_iter().step_by(2).collect();
    assert_eq!(PLACES, tags.len());
    for (i, a) in tags.iter().enumerate() {
        assert!(tags[i + 1..].iter().all(|b| a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y), "{a:?}");
        let key = hit(Camera::new(0.0), Point::new(a.x + a.w / 2.0, a.y + a.h / 2.0), true);
        assert_eq!(lounge.sleepers().nth(i).map(|s| s.0.to_owned()), key);
    }
}

/// Whole days in the room: people finish, several at once, go back to work, are removed, while the window changes its size.
#[test]
fn in_a_random_life_nobody_shares_a_place_and_the_order_holds_when_all_is_calm() {
    for seed in 1..=3u64 {
        let mut state = seed;
        let mut random = move |count: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize % count
        };
        let mut people = common::people(24, [0, 9, 20][seed as usize % 3]);
        let mut screen = Screen::new(&people, 320, 200, 0.25);
        let (mut most, mut done) = (0, people.sofa.first().and_then(|s| s.completed_at).unwrap_or(time::now()));
        for step in 0..700 {
            for _ in 0..[1, 1, 1, 2, 5][random(5)] {
                match random(9) {
                    0..=4 if !people.tables.is_empty() => {
                        let mut s = (*people.tables.remove(random(people.tables.len()))).clone();
                        done += 1000;
                        (s.status, s.completed_at) = (Finished, Some(done));
                        let s = Arc::new(s);
                        people.sofa.insert(0, s.clone());
                        people.sofa.truncate(classroom_core::MAX_RESTING);
                        if random(3) > 0 {
                            people.kept.push(s);
                        }
                    }
                    5 | 6 if !people.sofa.is_empty() => {
                        let mut s = (*people.sofa.remove(random(people.sofa.len()))).clone();
                        (s.status, s.completed_at) = ([Working, SessionStatus::NeedsYou][random(2)], None);
                        people.tables.push(Arc::new(s));
                    }
                    7 if !people.sofa.is_empty() && random(3) == 0 => drop(people.sofa.remove(random(people.sofa.len()))),
                    // Somebody who comes back from another computer
                    8 if people.sofa.len() > 2 && people.sofa.len() < 20 && random(4) == 0 => {
                        let i = random(people.sofa.len() - 1) + 1;
                        let mut s = (*people.sofa[i]).clone();
                        s.session_id = format!("late-{step}-{}", random(1 << 30));
                        people.sofa.insert(i, Arc::new(s));
                    }
                    _ => {}
                }
            }
            // They work somewhere else then, so that the tables stay about the same.
            people.tables.truncate(30);
            people.kept.retain(|k| people.sofa.iter().any(|s| s.key() == k.key()));
            screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
            if random(60) == 0 {
                let size = [Size::new(1280.0, 800.0), Size::new(700.0, 1100.0), Size::new(2000.0, 600.0)][random(3)];
                screen.view.resize(size, 0.25);
            }
            let is_calm = random(8) == 0;
            for _ in 0..if is_calm { 2400 } else { [1, 5, 20, 60][random(4)] } {
                screen.later(33);
                let mut seen = HashSet::new();
                // Only what happens, not the painting
                screen.view.draw(screen.surface.begin(320, 200, 0.25));
                for (key, spot) in screen.view.sleepers() {
                    assert!(seen.insert(spot), "seed {seed}, step {step}: {key} is not alone on {spot}");
                }
                if is_calm && !screen.view.is_anybody_moving() {
                    break;
                }
            }
            if is_calm {
                let sleepers: HashMap<_, _> = screen.view.sleepers().into_iter().collect();
                let places: Vec<usize> = people.sofa.iter().filter_map(|s| sleepers.get(s.key()).copied()).collect();
                assert_eq!(people.sofa.len(), places.len(), "seed {seed}, step {step}");
                assert!(is_in_order(&places, false) || is_in_order(&places, true), "seed {seed}, step {step}: {places:?}");
                most = most.max(places.len());
            }
        }
        assert!(most > 12, "only {most}");
    }
}

#[test]
fn walks_around_the_furniture() {
    let mut state = 4u64;
    let mut random = |from: i64, to: i64| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (from + ((state >> 33) as i64) % (to - from)) as f64
    };
    for _ in 0..60 {
        let count = random(1, 8) as usize;
        let furniture: Vec<Rect> = (0..count).map(|i| Rect::new((i % 3 * 700) as f64, (i / 3 * 420) as f64, random(200, 560), random(100, 260))).collect();
        let (from, to) = (p3(-90.0, random(-80, 900), 0.0), p3(2200.0, random(-80, 900), 0.0));
        let path = path_finder::find(from, to, &furniture);
        assert_eq!((Some(&from), Some(&to)), (path.first(), path.last()));
        for w in path.windows(2) {
            for i in 0..=40 {
                let at = w[0] + (w[1] - w[0]) * (i as f64 / 40.0);
                assert!(!furniture.iter().any(|f| f.contains(Point::new(at.x, at.y))), "{furniture:?} {path:?}");
            }
        }
    }
}
