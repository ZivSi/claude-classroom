//! What the mouse does in the room, and that nothing that arrives can upset it.

#[path = "../examples/common/mod.rs"]
mod common;

use classroom_core::{time, Clock, FakeClock, Question, Session, SessionReport, SessionStatus, SessionStore, DAY, HOUR, MINUTE, SECOND};
use classroom_gfx::{Point, Size, Surface};
use classroom_scene::failure::Offer;
use classroom_scene::scene_view::{SceneCursor, SceneEvent};
use common::{crowd, demo, people, People, Screen};
use std::sync::Arc;

const FLOOR: Point = Point::new(600.0, 250.0);

fn open(people: &People) -> Screen {
    let mut screen = Screen::new(people, 1280, 800, 1.0);
    wait(&mut screen, 5000);
    screen
}

fn wait(screen: &mut Screen, ms: i64) {
    for _ in 0..ms / 50 {
        screen.frame(50);
    }
}

fn click(screen: &mut Screen, at: Point) -> Option<SceneEvent> {
    screen.view.pointer_pressed(at, false, false);
    screen.view.pointer_released(at, false)
}

fn drag(screen: &mut Screen, from: Point, by: Point, right: bool) {
    screen.view.pointer_pressed(from, right, false);
    screen.view.pointer_moved(from + by * 0.5);
    screen.view.pointer_moved(from + by);
}

/// Where a click does something, found with the mouse.
fn find(screen: &mut Screen, wanted: impl Fn(SceneEvent) -> bool) -> Option<Point> {
    (0..130 * 210).map(|i| Point::new((i % 210) as f64 * 6.0, (i / 210) as f64 * 6.0)).find(|at| {
        screen.later(451); // Never a double-click
        click(screen, *at).is_some_and(&wanted)
    })
}

/// Everything that someone can click, found with the mouse.
fn everybody(screen: &mut Screen) -> Vec<String> {
    let mut found = Vec::new();
    for x in 0..106 {
        for y in 7..66 {
            screen.later(451); // Never a double-click
            if let Some(SceneEvent::SessionClicked(Some(s), _)) = click(screen, Point::new(x as f64 * 12.0, y as f64 * 12.0)) {
                found.push(s.key().to_owned());
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn everybody_can_be_clicked_from_every_side() {
    let people = demo();
    let mut all: Vec<String> = people.tables.iter().chain(&people.sofa).map(|s| s.key().to_owned()).collect();
    all.sort();
    let mut screen = open(&people);
    assert_eq!(all, everybody(&mut screen));
    drag(&mut screen, FLOOR, Point::new(-300.0, 0.0), true);
    screen.view.pointer_released(FLOOR, true);
    wait(&mut screen, 3000);
    assert_eq!(all, everybody(&mut screen));
}

/// More than there are places, in a small window too, and all of them come at once.
#[test]
fn everybody_on_a_full_sofa_can_be_clicked() {
    let (mut before, full) = (people(6, 0), people(6, 20));
    before.sofa = full.sofa[17..].to_vec();
    for (width, height, turn) in [(1280, 800, 0.0), (1280, 800, -300.0), (1000, 760, 400.0)] {
        let mut screen = Screen::new(&before, width, height, 1.0);
        wait(&mut screen, 1000);
        screen.view.set_sessions(&full.tables, &full.sofa, &full.kept);
        wait(&mut screen, 9000);
        drag(&mut screen, Point::new(20.0, 300.0), Point::new(turn, 0.0), true);
        screen.view.pointer_released(FLOOR, true);
        wait(&mut screen, 3000);
        assert!(!screen.view.is_anybody_moving() && screen.view.sleepers().len() == 20);
        let found = everybody(&mut screen);
        assert!(full.sofa.iter().all(|s| found.iter().any(|f| f == s.key())), "{width} {height} {turn}: {found:?}");
    }
}

#[test]
fn a_ghost_leaves_with_its_cross_and_the_sofa_opens_the_list() {
    let mut screen = open(&demo());
    let cross = find(&mut screen, |e| matches!(e, SceneEvent::RemoveClicked(s) if s.key() == "demo-ghost")).expect("it has one");
    // It is on its label, beside its name.
    screen.later(451);
    assert!(matches!(click(&mut screen, cross + Point::new(-30.0, 8.0)), Some(SceneEvent::SessionClicked(Some(s), None)) if s.key() == "demo-ghost"));
    screen.later(451);
    let sofa = find(&mut screen, |e| matches!(e, SceneEvent::SofaClicked)).expect("it has a name");
    screen.view.pointer_moved(sofa);
    assert_eq!(SceneCursor::Hand, screen.view.cursor());
    screen.later(451);
    assert!(matches!(click(&mut screen, FLOOR), Some(SceneEvent::SessionClicked(None, None))));
    // One of the team, at the table called Work
    assert!(find(&mut screen, |e| matches!(e, SceneEvent::SessionClicked(Some(s), Some(_)) if s.key() == "demo-5")).is_some());
}

#[test]
fn a_drag_is_no_click_and_a_double_click_shows_the_whole_room() {
    let mut screen = open(&demo());
    let usual = screen.pixels.clone();
    drag(&mut screen, FLOOR, Point::new(80.0, 40.0), false);
    assert_eq!(SceneCursor::Move, screen.view.cursor());
    assert!(screen.view.pointer_released(FLOOR, false).is_none());
    assert!(screen.view.is_moved() && screen.view.needs_draw());
    screen.frame(50);
    assert!(usual != screen.pixels);
    assert!(click(&mut screen, FLOOR).is_some());
    assert!(screen.view.is_moved());
    assert!(click(&mut screen, FLOOR).is_none());
    assert!(!screen.view.is_moved());
    // A double-click on someone is just a click.
    screen.view.wheel(FLOOR, 1.0);
    screen.frame(5000);
    let mut events = Vec::new();
    for _ in 0..2 {
        events.push(click(&mut screen, Point::new(890.0, 650.0)).is_some());
    }
    assert_eq!(vec![true, false], events);
}

#[test]
fn zooming_glides_and_stops_at_the_whole_room() {
    let mut screen = open(&demo());
    screen.view.wheel(FLOOR, 3.0);
    screen.frame(16);
    assert_eq!(Some(16), screen.view.next_frame().map(|t| t.as_millis()));
    wait(&mut screen, 2000);
    assert_eq!(Some(50), screen.view.next_frame().map(|t| t.as_millis()));
    assert!(screen.view.is_moved());
    screen.view.wheel(FLOOR, -20.0);
    wait(&mut screen, 2000);
    screen.view.show_all();
    assert!(!screen.view.is_moved());
}

#[test]
fn zooming_out_ends_with_the_whole_room() {
    let mut screen = open(&demo());
    screen.view.wheel(FLOOR, 6.0);
    wait(&mut screen, 2000);
    drag(&mut screen, FLOOR, Point::new(90.0, 40.0), false);
    screen.view.pointer_released(FLOOR, false);
    screen.view.wheel(Point::new(300.0, 600.0), -6.0);
    wait(&mut screen, 2000);
    assert!(!screen.view.is_moved());
}

#[test]
fn newcomers_wait_while_the_room_turns() {
    let (some, more) = (crowd(8), crowd(30));
    let mut screen = open(&some);
    drag(&mut screen, FLOOR, Point::new(60.0, 0.0), true);
    assert_eq!(SceneCursor::Turn, screen.view.cursor());
    screen.view.set_sessions(&more.tables, &more.sofa, &more.kept);
    screen.frame(50);
    screen.view.pointer_released(FLOOR, true);
    wait(&mut screen, 3000);
    assert_eq!(more.tables.len() + more.sofa.len(), everybody(&mut screen).len());
}

/// The second corner of the lounge makes the room stand differently.
#[test]
fn whoever_walks_goes_on_when_the_room_is_arranged_anew() {
    let done = |s: &Arc<Session>| Arc::new(Session { status: SessionStatus::Finished, completed_at: Some(s.last_seen), ..(**s).clone() });
    let mut now = people(9, 8);
    let mut screen = Screen::new(&now, 1920, 1080, 1.0);
    wait(&mut screen, 3000);
    let leave = |screen: &mut Screen, now: &mut People| {
        let one = done(&now.tables.remove(0));
        now.sofa.insert(0, one.clone());
        now.kept.push(one);
        screen.view.set_sessions(&now.tables, &now.sofa, &now.kept);
    };
    leave(&mut screen, &mut now);
    wait(&mut screen, 2000);
    let (first, before) = (now.sofa[0].key().to_owned(), screen.view.sleepers().len());
    leave(&mut screen, &mut now);
    let second = now.sofa[0].key().to_owned();
    wait(&mut screen, 1500);
    let lies = |screen: &Screen, key: &str| screen.view.sleepers().iter().any(|s| s.0 == key);
    assert_eq!(8, before);
    assert!(!lies(&screen, &first) && !lies(&screen, &second) && screen.view.is_anybody_moving());
    // Back to work on the way: walks to the chair, also when the window gets another shape meanwhile.
    let back = now.sofa.remove(0);
    now.kept.retain(|s| s.key() != back.key());
    now.tables.push(Arc::new(Session { status: SessionStatus::Working, completed_at: None, ..(*back).clone() }));
    screen.view.set_sessions(&now.tables, &now.sofa, &now.kept);
    screen.view.resize(classroom_gfx::Size::new(700.0, 1000.0), 1.0);
    wait(&mut screen, 200);
    assert!(screen.view.is_anybody_moving());
    wait(&mut screen, 90_000);
    assert!(lies(&screen, &first) && !lies(&screen, &second) && !screen.view.is_anybody_moving());
}

#[test]
fn a_click_on_someone_walking_stops_them() {
    let arrival = |clicks: bool| {
        let mut now = people(3, 0);
        let mut screen = Screen::new(&now, 1280, 800, 1.0);
        wait(&mut screen, 3000);
        let one = Arc::new(Session { status: SessionStatus::Finished, completed_at: Some(now.tables[0].last_seen), ..(*now.tables.remove(0)).clone() });
        screen.view.set_sessions(&now.tables, std::slice::from_ref(&one), std::slice::from_ref(&one));
        wait(&mut screen, 2500);
        if clicks {
            // Only those who walk are not at a table and not on the sofa yet.
            let at = (0..106 * 60).map(|i| Point::new((i % 106 * 12) as f64, (84 + i / 106 * 12) as f64)).find(|at| {
                screen.later(451);
                screen.ticks -= 451;
                screen.view.pointer_moved(*at);
                screen.view.cursor() == SceneCursor::Hand && matches!(click(&mut screen, *at), Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == one.key())
            });
            assert!(at.is_some());
        }
        let mut ms = 0;
        while screen.view.sleepers().is_empty() && ms < 60_000 {
            wait(&mut screen, 50);
            ms += 50;
        }
        ms
    };
    let longer = arrival(true) - arrival(false);
    assert!((2900..=3600).contains(&longer), "{longer}");
}

/// Its popup would stay behind.
#[test]
fn nobody_is_under_a_resting_mouse_after_they_left() {
    let now = people(3, 0);
    let mut screen = open(&now);
    let spot = (0..106 * 60).map(|i| Point::new((i % 106 * 12) as f64, (84 + i / 106 * 12) as f64)).find(|at| {
        screen.view.pointer_moved(*at);
        screen.view.cursor() == SceneCursor::Hand
    });
    assert!(spot.is_some());
    screen.view.set_sessions(&[], &now.tables[..1], &[]);
    assert_eq!(SceneCursor::Default, screen.view.cursor());
}

#[test]
fn nobody_is_under_a_resting_mouse_after_the_room_made_way_for_a_card() {
    let mut screen = open(&people(3, 0));
    // The one furthest to the right moves the most.
    let spot = (0..106 * 60).rev().map(|i| Point::new((i / 60 * 12) as f64, (84 + i % 60 * 12) as f64)).find(|at| {
        screen.later(451);
        matches!(click(&mut screen, *at), Some(SceneEvent::SessionClicked(Some(_), _)))
    });
    screen.view.pointer_moved(spot.unwrap());
    assert_eq!(SceneCursor::Hand, screen.view.cursor());
    screen.view.set_insets(24.0, 96.0, 700.0, 24.0);
    wait(&mut screen, 3000);
    assert_eq!(SceneCursor::Default, screen.view.cursor());
}

#[test]
fn the_popup_changes_when_others_on_the_sofa_move_over() {
    let at_first = people(3, 20);
    let mut now = people(3, 20);
    let mut new = (*now.sofa[0]).clone();
    (new.session_id, new.completed_at) = ("new".into(), new.completed_at.map(|t| t + 1));
    now.sofa.insert(0, Arc::new(new));
    for i in 0..60 {
        let mut screen = Screen::new(&at_first, 1280, 800, 1.0);
        screen.frame(5000);
        screen.frame(5000);
        let at = Point::new(400.0 + (i % 12 * 70) as f64, 300.0 + (i / 12 * 60) as f64);
        screen.view.pointer_moved(at);
        screen.view.set_sessions(&now.tables, &now.sofa, &now.kept);
        for _ in 0..150 {
            screen.later(100);
            screen.view.draw(screen.surface.begin(1280, 800, 1.0));
        }
        assert!(!screen.view.is_anybody_moving());
        screen.view.pointer_moved(at);
        assert!(!screen.view.needs_draw(), "somebody else is at {at:?}");
    }
}

#[test]
fn an_empty_room_needs_no_pictures() {
    let nobody = People { tables: Vec::new(), sofa: Vec::new(), kept: Vec::new() };
    let mut screen = Screen::new(&nobody, 640, 480, 1.0);
    screen.frame(50);
    assert!(screen.view.next_frame().is_none() && !screen.view.needs_draw());
}

#[test]
fn whatever_happens_it_goes_on() {
    let mut state = 7u64;
    let mut random = move |count: u64| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) % count
    };
    let all: Vec<Session> = crowd(40).tables.iter().map(|s| (**s).clone()).collect();
    let mut screen = open(&crowd(8));
    screen.view.set_pastimes(true);
    // Where the mouse rests in the window with no button down
    let (mut rests, mut down) = (None, None);
    for step in 0..1500 {
        let at = Point::new(random(1300) as f64, random(820) as f64);
        match random(12) {
            0 | 1 => {
                let (mut tables, mut sofa, mut kept) = (Vec::new(), Vec::new(), Vec::new());
                let count = random(all.len() as u64) as usize;
                for s in &all[..count] {
                    let mut s = s.clone();
                    match random(5) {
                        0 => {
                            s.completed_at = Some(s.last_seen);
                            let s = Arc::new(s);
                            sofa.push(s.clone());
                            if random(2) == 0 {
                                kept.push(s);
                            }
                        }
                        1 => {}
                        n => {
                            s.status = [SessionStatus::Working, SessionStatus::Working, SessionStatus::Finished][n as usize - 2];
                            tables.push(Arc::new(s));
                        }
                    }
                }
                screen.view.set_sessions(&tables, &sofa, &kept);
            }
            2 => {
                let right = random(2) == 0;
                screen.view.pointer_pressed(at, right, random(4) == 0);
                (rests, down) = (None, down.or(Some(right)));
            }
            3 => {
                let right = random(2) == 0;
                drop(screen.view.pointer_released(at, right));
                if down == Some(right) {
                    down = None;
                }
            }
            4 => screen.view.wheel(at, random(9) as f64 - 4.0),
            5 => {
                screen.view.pointer_left();
                rests = None;
            }
            6 if random(6) == 0 => {
                screen.view.capture_lost();
                down = None;
            }
            7 if random(8) == 0 => screen.view.resize(classroom_gfx::Size::new(random(1300) as f64, random(800) as f64), 1.0),
            8 => screen.view.set_insets(24.0, 96.0, if random(2) == 0 { 24.0 } else { 408.0 }, 24.0),
            9 if random(9) == 0 => screen.view.show_all(),
            _ => {
                screen.view.pointer_moved(at);
                rests = down.is_none().then_some(at);
            }
        }
        screen.frame([0, 16, 50, 400, 3000][random(5) as usize]);
        // Only the changed parts are painted, yet nothing old stays in the window.
        if step % 5 == 0 {
            let mut anew = vec![0; screen.pixels.len()];
            screen.surface.finish(&mut anew, false);
            assert!(anew == screen.pixels, "step {step}: the window shows something old");
        }
        // Once all is calm, nobody has a popup who is not under the mouse.
        if let (Some(at), 0) = (rests, random(4)) {
            wait(&mut screen, 4000);
            screen.view.pointer_moved(at);
            assert!(!screen.view.needs_draw(), "step {step}: the popup was not that of whoever is at {at:?}");
        }
    }
}

/// What stands still below hands, notebooks and pencils is kept. Nothing of an earlier picture may stay, near and far.
#[test]
fn moving_pencils_leave_nothing_behind() {
    let mut now = people(8, 2);
    for (i, s) in now.tables.iter_mut().enumerate() {
        let s = Arc::make_mut(s);
        (s.status, s.plan_mode, s.action) = (SessionStatus::Working, i % 4 != 3, String::new());
    }
    let mut screen = open(&now);
    for round in 0..8 {
        if round == 4 {
            screen.view.wheel(Point::new(500.0, 420.0), 4.0);
            wait(&mut screen, 1000);
        }
        // Longer than it takes to write and to scratch the head, all together.
        for picture in 0..37 {
            assert!(screen.frame(50).2 > 0.0, "round {round}, picture {picture}: nobody moves");
        }
        let mut anew = vec![0; screen.pixels.len()];
        screen.surface.finish(&mut anew, false);
        assert!(anew == screen.pixels, "round {round}: the window shows something old");
    }
}

#[test]
fn the_card_of_a_stopped_session_can_be_reached_and_clicked() {
    let mut now = people(3, 0);
    let error = Question { agent: String::new(), call: String::new(), at: 0, activity: None, action: None, error: Some("API Error: 529 Overloaded".into()), reply: false };
    let one = Arc::new(Session { status: SessionStatus::NeedsYou, questions: vec![error], ..(*now.tables[0]).clone() });
    now.tables[0] = one.clone();
    let mut screen = open(&now);
    let offer = Offer { hint: "Hint".into(), button: "Resume" };
    screen.view.set_offers([(one.key().to_owned(), offer)].into());
    // The one that answers to a click on its body
    let body = (0..106 * 60).map(|i| Point::new((i % 106 * 12) as f64, (84 + i / 106 * 12) as f64)).filter(|at| {
        screen.later(451);
        matches!(click(&mut screen, *at), Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == one.key())
    });
    let body = body.max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    // Straight up from there, the mouse gets to the card and its button.
    screen.view.pointer_moved(body);
    let mut resumed = false;
    for up in 0..400 {
        for aside in [0.0, -60.0, -120.0] {
            let at = Point::new((body.x + aside).max(20.0), body.y - up as f64); // Still in the window
            screen.later(451);
            screen.view.pointer_moved(at);
            resumed |= matches!(click(&mut screen, at), Some(SceneEvent::OfferClicked(s)) if s.key() == one.key());
        }
        screen.view.pointer_moved(body + Point::new(0.0, -up as f64));
    }
    assert!(resumed);
}

/// The teacher has a strip of the window for itself. What the mouse shows is not under it, and nobody who is behind it can be clicked.
#[test]
fn the_strip_of_the_small_claude_covers_no_popup_and_nobody_is_hit_through_it() {
    let mut now = people(12, 0);
    let error = Question { agent: String::new(), call: String::new(), at: 0, activity: None, action: None, error: Some("API Error: 529 Overloaded".into()), reply: false };
    for one in &mut now.tables {
        *one = Arc::new(Session { status: SessionStatus::NeedsYou, questions: vec![error.clone()], ..(**one).clone() });
    }
    // So low that the room fills all of it.
    let mut screen = Screen::new(&now, 1280, 560, 1.0);
    screen.view.set_offers(now.tables.iter().map(|s| (s.key().to_owned(), Offer { hint: "Hint".into(), button: "Resume" })).collect());
    screen.view.set_has_teacher(true);
    screen.view.teacher = Some("Somebody needs you.".into());
    wait(&mut screen, 3000);
    let strip = 96.0 + 94.0;
    // Everybody has a button above the head, and the mouse gets there.
    let mut bodies: std::collections::HashMap<String, Point> = Default::default();
    for i in 0..106 * 60 {
        let at = Point::new((i % 106 * 12) as f64, (84 + i / 106 * 12) as f64);
        screen.view.pointer_left();
        screen.later(451);
        if let Some(SceneEvent::SessionClicked(Some(s), _)) = click(&mut screen, at) {
            bodies.insert(s.key().to_owned(), at);
        }
    }
    assert_eq!(12, bodies.len());
    for (key, body) in bodies {
        let mut resumed = false;
        // Straight up, or soon to the side, where the card is of whoever sits close to the edge.
        for (aside, soon) in [(0.0, 50.0), (-60.0, 50.0), (-120.0, 50.0), (-90.0, 6.0)] {
            screen.view.pointer_left();
            screen.view.pointer_moved(body);
            for up in 0..200 {
                let at = body + Point::new(aside * (up as f64 / soon).min(1.0), -2.0 * up as f64);
                screen.later(451);
                screen.view.pointer_moved(at);
                let hit = click(&mut screen, at);
                let is_somebody = matches!(hit, Some(SceneEvent::OfferClicked(_) | SceneEvent::SessionClicked(Some(_), _)));
                assert!(at.y > strip || !is_somebody, "a part of the card of {key} is behind the words of the teacher, at {at:?}");
                resumed |= matches!(hit, Some(SceneEvent::OfferClicked(s)) if s.key() == key);
            }
        }
        assert!(resumed, "{key}");
    }
    // Close to somebody, and dragged so that others are behind the strip.
    choose(&mut screen, Some(now.tables[0].key()));
    wait(&mut screen, 2000);
    let from = Point::new(640.0, 500.0);
    for _ in 0..8 {
        drag(&mut screen, from, Point::new(35.0, -70.0), false);
        screen.view.pointer_released(from, false);
        for i in 0..106 * 6 {
            let at = Point::new((i % 106 * 12) as f64, (100 + i / 106 * 12) as f64);
            screen.later(451);
            let hit = click(&mut screen, at);
            assert!(matches!(hit, Some(SceneEvent::SessionClicked(None, _)) | None), "{at:?}: {hit:?}");
        }
    }
}

/// Nobody looked while a lot happened. Then everybody is where they belong at once, and nothing is acted out again.
#[test]
fn nothing_is_made_up_for_after_a_long_absence() {
    let done = |s: &Arc<Session>| Arc::new(Session { status: SessionStatus::Finished, completed_at: Some(s.last_seen), agents: Vec::new(), ..(**s).clone() });
    let before = people(24, 3);
    let mut after = people(24, 3);
    for i in [0, 4, 8] {
        after.tables[i] = done(&after.tables[i]); // The one in the middle had a team.
    }
    let gone: Vec<_> = [13, 20].iter().map(|i| done(&after.tables[*i])).collect();
    after.tables.retain(|s| gone.iter().all(|g| g.key() != s.key()));
    after.sofa.splice(0..0, gone);
    after.kept = after.sofa[..2].to_vec();
    let mut screen = open(&before);
    screen.view.wheel(FLOOR, 3.0);
    wait(&mut screen, 2000);
    screen.view.skip_ahead();
    screen.view.set_sessions(&after.tables, &after.sofa, &after.kept);
    screen.frame(50);
    assert!(!screen.view.is_anybody_moving() && screen.view.is_moved());
    assert_eq!(after.sofa.len(), screen.view.sleepers().len());
    // Without it, they walk there now.
    let mut other = open(&before);
    other.view.set_sessions(&after.tables, &after.sofa, &after.kept);
    other.frame(50);
    assert!(other.view.is_anybody_moving());
}

/// The room fades in when a window of another shape arranges it anew. That must not flash.
#[test]
fn no_flash_in_the_evening_when_the_window_changes() {
    classroom_scene::night::set_level(1.0);
    let mut screen = Screen::new(&people(9, 8), 1600, 700, 1.0);
    wait(&mut screen, 3000);
    let wall = screen.pixels[0];
    (screen.width, screen.height, screen.pixels) = (700, 1000, vec![0; 700 * 1000]);
    screen.view.resize(Size::new(700.0, 1000.0), 1.0);
    let light = |pixel: &u32| (0..3).map(|i| pixel >> (8 * i) & 255).sum::<u32>();
    for step in 0..30 {
        screen.frame(16);
        assert!(screen.pixels[0].to_be_bytes().iter().zip(wall.to_be_bytes()).all(|(a, b)| a.abs_diff(b) <= 2), "{step}: {:x} {wall:x}", screen.pixels[0]);
        if step == 1 {
            let bright = screen.pixels.iter().filter(|p| light(p) > light(&wall) + 60).count();
            assert!(bright < 1000, "{bright} pixels are bright at once");
        }
    }
    classroom_scene::night::set_level(0.0);
}

/// Seven days in a few seconds, as a page sees them that is never closed: busy hours, nights, and pauses of any length.
#[test]
fn after_a_week_everybody_is_still_where_they_belong() {
    let mut seed = 11u64;
    let mut random = move |count: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % count
    };
    let start = time::now();
    let clock = Arc::new(FakeClock::new(start));
    let store = SessionStore::new(clock.clone());
    let nobody = People { tables: Vec::new(), sofa: Vec::new(), kept: Vec::new() };
    let mut screen = Screen::new(&nobody, 480, 300, 0.5);
    screen.view.set_pastimes(true);
    let (mut open, mut count, mut calm) = (Vec::<String>::new(), 0, 0);
    while clock.now() - start < 7 * DAY {
        for _ in 0..random(25) {
            if open.len() < 3 || (open.len() < 30 && random(4) == 0) {
                count += 1;
                open.push(format!("s{count}"));
            }
            let at = random(open.len() as u64) as usize;
            let id = open[at].clone();
            let status = [SessionStatus::Working, SessionStatus::Working, SessionStatus::NeedsYou, SessionStatus::Finished][random(4) as usize];
            let ended = random(8) == 0;
            if ended {
                open.swap_remove(at);
            }
            let agent = (status == SessionStatus::Working && random(3) == 0).then(|| format!("a{}", random(4)));
            let account = Some(format!("account-{}", id.len() % 3));
            store.apply(&SessionReport { sent_at: clock.now(), session_id: id, account_id: account, status: Some(status), agent, agent_done: random(3) == 0, ended, ..Default::default() });
            if random(2) == 0 {
                let look = store.look();
                if let Some(s) = look.tables.get(random(look.tables.len().max(1) as u64) as usize) {
                    if random(6) == 0 { store.remove(s.key()) } else { drop(store.dismiss(s.key())) }
                }
            }
            let ms = 1 + random(4000) as i64;
            clock.add(ms);
            let look = store.look();
            screen.view.set_sessions(&look.tables, &look.sofa, &look.kept);
            screen.frame(ms);
        }
        // Then it is calm, for a minute or for a night. The page looks every ten seconds.
        let pause = [MINUTE, 20 * MINUTE, 3 * HOUR, 12 * HOUR][random(4) as usize];
        for step in 0..60 {
            clock.add(if step == 30 { pause } else { SECOND });
            let look = store.look();
            screen.view.set_sessions(&look.tables, &look.sofa, &look.kept);
            for _ in 0..if step == 30 { 1 } else { 4 } {
                screen.frame(if step == 30 { pause } else { 250 });
            }
        }
        let look = store.look();
        let mut rest: Vec<&str> = look.sofa.iter().map(|s| s.key()).collect();
        let (mut there, mut places): (Vec<&str>, Vec<usize>) = screen.view.sleepers().into_iter().unzip();
        rest.sort_unstable();
        there.sort_unstable();
        places.sort_unstable();
        places.dedup();
        // Somebody may just be at the whiteboard.
        assert!(!screen.view.is_anybody_moving() || screen.view.writer().is_some(), "somebody walks for ever");
        assert_eq!(rest, there, "somebody is missing on the sofa, or a ghost lies there");
        assert!(there.len() <= 20 && places.len() == there.len(), "two share a place");
        calm += 1;
    }
    assert!(calm > 20 && count > 100, "{calm} {count}");
    let look = store.look();
    let mut all: Vec<String> = look.tables.iter().chain(&look.sofa).map(|s| s.key().to_owned()).collect();
    all.sort();
    // The same view in a larger window, and it still answers the mouse.
    (screen.width, screen.height, screen.scale, screen.pixels) = (1280, 800, 1.0, vec![0; 1280 * 800]);
    screen.view.resize(Size::new(1280.0, 800.0), 1.0);
    screen.surface = Surface::new();
    wait(&mut screen, 5000);
    assert_eq!(all, everybody(&mut screen));
}

/// Selects somebody like the windows do after a click.
fn choose(screen: &mut Screen, key: Option<&str>) {
    screen.view.selected_key = key.map(str::to_owned);
    wait(screen, 3000);
}

#[test]
fn whoever_is_clicked_comes_close_and_the_floor_shows_the_whole_room_again() {
    let people = demo();
    let mut screen = open(&people);
    let middle = Point::new(640.0, 436.0);
    for s in people.tables.iter().chain(&people.sofa) {
        screen.later(500);
        choose(&mut screen, Some(s.key()));
        assert!(screen.view.is_moved());
        let hit = click(&mut screen, middle);
        // The × of a ghost or a label can be in front of it.
        assert!(matches!(&hit, Some(SceneEvent::SessionClicked(Some(found), _)) if found.key() == s.key()), "{}: {hit:?}", s.key());
        assert!(!screen.view.is_anybody_moving(), "it has arrived");
    }
    choose(&mut screen, None);
    assert!(!screen.view.is_moved());
}

#[test]
fn another_click_after_the_whole_room_comes_close_again() {
    let mut screen = open(&demo());
    let middle = Point::new(640.0, 436.0);
    choose(&mut screen, Some("demo-3"));
    screen.view.show_all();
    wait(&mut screen, 3000);
    assert!(!screen.view.is_moved());
    // Where it is in the whole room.
    let places = (100..780).step_by(10).flat_map(|y| (20..1260).step_by(10).map(move |x| Point::new(f64::from(x), f64::from(y))));
    for at in places {
        screen.later(500);
        if matches!(click(&mut screen, at), Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == "demo-3") {
            break;
        }
    }
    wait(&mut screen, 3000);
    assert!(screen.view.is_moved(), "it is still far away");
    assert!(matches!(click(&mut screen, middle), Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == "demo-3"));
}

#[test]
fn the_view_belongs_to_the_person_who_moves_it() {
    let mut screen = open(&demo());
    choose(&mut screen, Some("demo-3"));
    let at = Point::new(640.0, 436.0);
    drag(&mut screen, at, Point::new(200.0, 0.0), false);
    screen.view.pointer_released(at, false);
    screen.later(500);
    wait(&mut screen, 2000);
    assert!(!matches!(click(&mut screen, at), Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == "demo-3"), "it was pulled back");
    // The floor still brings back the whole room.
    choose(&mut screen, None);
    assert!(!screen.view.is_moved());
    // Nobody was chosen, so the zoom of the person stays.
    screen.view.wheel(at, 3.0);
    choose(&mut screen, None);
    assert!(screen.view.is_moved());
    choose(&mut screen, Some("nobody"));
    choose(&mut screen, None);
    assert!(screen.view.is_moved());
}

/// How many pixels of a part of the window are different: left, top, right, bottom.
fn changes(screen: &Screen, before: &[u32], area: [usize; 4]) -> usize {
    let [left, top, right, bottom] = area;
    let width = screen.width as usize;
    (top..bottom).flat_map(|y| (left..right).map(move |x| y * width + x)).filter(|i| {
        // The ground that fades out can round a colour by one.
        let (old, new) = (before[*i].to_le_bytes(), screen.pixels[*i].to_le_bytes());
        old.iter().zip(new).any(|(a, b)| a.abs_diff(b) > 1)
    }).count()
}

#[test]
fn whoever_deserves_attention_is_in_a_spotlight_and_the_small_claude_says_why() {
    let people = demo();
    let mut screen = open(&people);
    screen.frame(0);
    let usual = screen.pixels.clone();
    assert!(!screen.view.needs_draw());
    // Without a selection, only the teacher comes.
    screen.view.teacher = Some("Answer its question.".into());
    assert!(screen.view.needs_draw());
    for _ in 0..20 {
        screen.frame(0);
    }
    assert!(usual == screen.pixels, "it fades in, and no time has passed");
    wait(&mut screen, 1000);
    assert!(!screen.view.needs_draw());
    let areas = screen.view.teacher_areas();
    assert!(areas.iter().all(|a| a.w > 50.0));
    // A click on it is for nobody, and it hides whoever is behind it.
    let [claude, bubble] = areas.map(|a| a.center());
    for at in [claude, bubble] {
        screen.later(500);
        assert!(click(&mut screen, at).is_none());
        screen.view.pointer_moved(at);
        assert_eq!(SceneCursor::Default, screen.view.cursor());
    }
    // Once the one in view has what it needs, it leads to the next one: one for each click, and not with the right button.
    screen.view.teacher_leads = true;
    for at in [claude, bubble] {
        screen.later(500);
        screen.view.pointer_moved(at);
        assert_eq!(SceneCursor::Hand, screen.view.cursor());
        assert!(matches!(click(&mut screen, at), Some(SceneEvent::TeacherClicked)));
        assert!(click(&mut screen, at).is_none(), "a double-click is one step");
        screen.later(500);
        screen.view.pointer_pressed(at, true, false);
        assert!(screen.view.pointer_released(at, true).is_none());
    }
    screen.view.teacher_leads = false;
    screen.view.pointer_left();
    for s in people.tables.iter().chain(&people.sofa) {
        screen.view.teacher = None;
        choose(&mut screen, Some(s.key()));
        let before = screen.pixels.clone();
        screen.view.teacher = Some("Answer its question.".into());
        screen.frame(0);
        // The room around it is darker.
        wait(&mut screen, 1000);
        assert!(changes(&screen, &before, [0, 100, 1280, 800]) > 500_000, "{} is in no spotlight", s.key());
        let brightness = |all: &[u32]| all.iter().flat_map(|p| p.to_le_bytes()).map(u64::from).sum::<u64>() / all.len() as u64;
        let (before, now) = (brightness(&before), brightness(&screen.pixels));
        assert!(now + 40 < before, "{}: {before} and {now}", s.key());
        let wait = screen.view.next_frame().map_or(0, |t| t.as_millis());
        assert!((33..=100).contains(&wait), "{wait}");
    }
    // Both leave.
    screen.view.teacher = None;
    assert!(screen.view.needs_draw());
    choose(&mut screen, None);
    assert!(!screen.view.needs_draw());
    assert!(screen.view.teacher_areas().iter().all(|a| a.w == 0.0));
    screen.later(500);
    assert!(click(&mut screen, claude).is_some());
}

/// It was dark for a moment where somebody had been who left while the light was on them.
#[test]
fn the_light_goes_out_softly_when_somebody_leaves() {
    let mut people = people(6, 0);
    let mut screen = open(&people);
    choose(&mut screen, Some("crowd-0"));
    screen.view.teacher = Some("Answer its question.".into());
    wait(&mut screen, 3000);
    // Beside them, where only the floor is.
    let bright = |screen: &Screen| {
        let row = |y: usize| (520..760).map(move |x| (x, y));
        (330..540).step_by(3).flat_map(row).filter(|(x, y)| screen.pixels[y * 1280 + x] & 0xFF > 0xC8).count()
    };
    let before = bright(&screen);
    people.tables.retain(|s| s.key() != "crowd-0");
    screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
    (screen.view.selected_key, screen.view.teacher) = (None, None);
    screen.frame(20);
    assert!(bright(&screen) * 10 > before * 7, "{before} pixels, and then {}", bright(&screen));
}

#[test]
fn the_small_claude_stays_in_its_part_of_the_window() {
    let nobody = People { tables: Vec::new(), sofa: Vec::new(), kept: Vec::new() };
    let long = "Tell it which folder it may clean up. ".repeat(20);
    let wide = "W".repeat(3000);
    let windows = [
        (380, 700, [12, 96, 12, 24]),
        (420, 700, [12, 96, 12, 300]),
        (1280, 800, [24, 96, 408, 24]),
        (700, 360, [24, 96, 408, 24]),
    ];
    for (width, height, insets) in windows {
        for words in ["Hi", &long, &wide, "", " \n\u{0} ", "\u{6f22}\u{1f600}\n\nb"] {
            let mut screen = Screen::new(&nobody, width, height, 1.0);
            let [left, top, right, bottom] = insets.map(|i| i as f64);
            screen.view.set_insets(left, top, right, bottom);
            screen.frame(0);
            let before = screen.pixels.clone();
            assert!(screen.view.next_frame().is_none());
            screen.view.teacher = Some(words.into());
            for _ in 0..20 {
                screen.frame(50);
                assert!(screen.view.next_frame().is_some_and(|t| t.as_millis() >= 50));
            }
            let all = changes(&screen, &before, [0, 0, width as usize, height as usize]);
            // The shadow of its bubble may reach a little further.
            let own = [insets[0], insets[1], width as usize - insets[2], height as usize - insets[3] + 3];
            assert!(all > 900, "{width} {words:?}");
            assert_eq!(all, changes(&screen, &before, own), "{width} {words:?}");
            screen.view.teacher = None;
            wait(&mut screen, 1000);
            assert!(before == screen.pixels && screen.view.next_frame().is_none());
        }
    }
}

/// Nobody who can be clicked is behind the teacher. Returns whether it is there.
fn hides_nobody(screen: &mut Screen, what: &str) -> bool {
    let areas = screen.view.teacher_areas();
    let teacher = screen.view.teacher.take();
    for area in areas.iter().filter(|a| a.w > 0.0) {
        for i in 0..=12 {
            for j in 0..=6 {
                screen.later(500);
                let at = Point::new(area.x + area.w * i as f64 / 12.0, area.y + area.h * j as f64 / 6.0);
                let hit = click(screen, at);
                assert!(!matches!(&hit, Some(SceneEvent::SessionClicked(Some(_), _) | SceneEvent::RemoveClicked(_))), "{what}: {at:?} {hit:?}");
            }
        }
    }
    screen.view.teacher = teacher;
    areas.iter().all(|a| a.w > 0.0)
}

#[test]
fn the_small_claude_hides_nobody_in_the_whole_room() {
    let windows = [(1280, 800, [24, 96, 24, 24]), (1280, 800, [24, 96, 408, 24]), (700, 500, [24, 96, 24, 24]), (420, 700, [24, 96, 24, 330]),
        (300, 340, [24, 96, 24, 24]), (200, 240, [24, 96, 24, 24])];
    for (name, people) in [("demo", demo()), ("crowd", crowd(36))] {
        for (width, height, insets) in windows {
            let [left, top, right, bottom] = insets.map(|i| i as f64);
            let mut screen = Screen::new(&people, width, height, 1.0);
            screen.view.set_insets(left, top, right, bottom);
            screen.view.set_has_teacher(true);
            screen.view.teacher = Some("Answer its question about the plan. Then it can go on by itself. ".repeat(3));
            wait(&mut screen, 4000);
            let what = format!("{name} {width}x{height} {insets:?}");
            assert!(hides_nobody(&mut screen, &what) || height <= 340, "{what}: it is not there");
            // Also from the other sides.
            for turn in [60.0, 110.0, 170.0] {
                let from = Point::new(width as f64 / 2.0, height as f64 - 60.0);
                drag(&mut screen, from, Point::new(turn, 0.0), true);
                screen.view.pointer_released(from, true);
                screen.view.pointer_left();
                wait(&mut screen, 2500);
                hides_nobody(&mut screen, &format!("{what} turned by {turn}"));
            }
        }
    }
}

/// The names at the top of the room are as clear as without it.
#[test]
fn the_ground_of_the_small_claude_ends_where_the_room_begins() {
    let (people, start) = (demo(), time::now());
    let show = |teacher: Option<&str>| {
        let mut screen = Screen::new(&people, 1280, 800, 1.0);
        screen.start = start; // Some count the seconds.
        screen.view.set_has_teacher(true);
        screen.view.teacher = teacher.map(Into::into);
        wait(&mut screen, 8000);
        screen
    };
    let without = show(None).pixels;
    let with = show(Some("Somebody needs you."));
    // Only near its end: how soon a figure is drawn from a kept picture depends on the speed of the computer.
    assert_eq!(0, changes(&with, &without, [0, 96 + 78, 1280, 96 + 78 + 30]));
    assert!(changes(&with, &without, [0, 96, 1280, 96 + 78]) > 1000);
}

/// Half a name of a table was to be seen there, and faintly whoever was behind it.
#[test]
fn nothing_shines_through_the_strip_of_the_small_claude() {
    let people = demo();
    let mut screen = Screen::new(&people, 1200, 800, 1.0);
    screen.view.set_has_teacher(true);
    screen.view.set_insets(24.0, 96.0, 408.0, 24.0);
    screen.view.teacher = Some("Keep notes.".into());
    for s in &people.tables {
        screen.view.selected_key = Some(s.key().to_owned());
        wait(&mut screen, 4000);
        let width = screen.width as usize;
        let floor = screen.pixels[0];
        // To the right of its bubble. The room begins to show at the very end of the strip.
        let words = screen.view.teacher_areas()[1].right() as usize + 10;
        let other = (0..96 + 60).flat_map(|y| (words..width).map(move |x| y * width + x)).filter(|i| screen.pixels[*i] != floor).count();
        assert_eq!(0, other, "{}", s.key());
    }
}

/// The room jumped by half the width of the card, and then glided back.
#[test]
fn the_room_does_not_jump_when_a_card_opens_or_closes() {
    let (people, start) = (demo(), time::now());
    for zoom in [0.0, 3.0] {
        let mut screen = Screen::new(&people, 1280, 800, 1.0);
        screen.start = start;
        wait(&mut screen, 5000);
        screen.view.wheel(FLOOR, zoom);
        wait(&mut screen, 2000);
        for right in [408.0, 24.0] {
            screen.frame(0);
            let before = screen.pixels.clone();
            screen.view.set_insets(24.0, 96.0, right, 24.0);
            screen.frame(0);
            let moved = changes(&screen, &before, [0, 0, 1280, 800]);
            assert!(moved < 3000, "{moved} pixels at zoom {zoom}, {right}");
            wait(&mut screen, 3000);
            assert!(zoom > 0.0 || changes(&screen, &before, [0, 0, 1280, 800]) > 20_000, "but then it makes room");
        }
    }
}

/// Whoever is selected, whatever it says, whatever is open and wherever the room is: it stands in the same place.
#[test]
fn the_small_claude_never_moves() {
    let mut screen = open(&demo());
    screen.view.set_has_teacher(true);
    screen.view.teacher = Some("Answer its question.".into());
    wait(&mut screen, 1000);
    let place = screen.view.teacher_areas();
    assert!(place[1].w > 0.0);
    for key in [Some("demo-1"), Some("demo-3"), None, Some("demo-done-1"), Some("demo-5"), None] {
        screen.view.set_insets(24.0, 96.0, if key.is_some() { 408.0 } else { 24.0 }, if key.is_some() { 200.0 } else { 24.0 });
        screen.view.selected_key = key.map(Into::into);
        for _ in 0..60 {
            screen.frame(50);
            assert_eq!(place, screen.view.teacher_areas(), "{key:?}");
        }
        if let Some(key) = key {
            let teacher = screen.view.teacher.take();
            let hit = click(&mut screen, Point::new(448.0, 96.0 + 94.0 + 213.0));
            assert!(matches!(&hit, Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == key), "{key} is in the middle below it: {hit:?}");
            screen.view.teacher = teacher;
            screen.later(500);
        }
    }
    let from = Point::new(640.0, 436.0);
    drag(&mut screen, from, place[0].center() - from, false);
    screen.view.pointer_released(place[0].center(), false);
    wait(&mut screen, 2000);
    assert_eq!(place, screen.view.teacher_areas());
    // Other words only change its bubble, and it comes back to the same place.
    screen.view.teacher = Some("Look at its plan, and tell it what is missing. ".repeat(9));
    wait(&mut screen, 1000);
    let long = screen.view.teacher_areas();
    assert_eq!((place[0], place[1].x), (long[0], long[1].x));
    assert!(long[1].bottom() <= 96.0 + 94.0 + 0.5, "{long:?}");
    screen.view.teacher = None;
    wait(&mut screen, 1000);
    screen.view.teacher = Some("Answer its question.".into());
    wait(&mut screen, 1000);
    assert_eq!(place, screen.view.teacher_areas());
}

#[test]
fn a_lesson_is_there_once_and_leaves_with_a_click_or_by_itself() {
    let mut screen = open(&demo());
    let someone = find(&mut screen, |e| matches!(e, SceneEvent::SessionClicked(Some(_), _))).expect("there are many");
    screen.view.teach("What the sofa is for");
    wait(&mut screen, 1000);
    let shown = screen.pixels.clone();
    // The same one again does not begin anew.
    screen.view.teach("What the sofa is for");
    screen.frame(0);
    assert!(shown == screen.pixels);
    assert_eq!(Some("What the sofa is for"), screen.view.lesson());
    // The first click is only for the lesson, whatever is below it.
    screen.view.pointer_moved(someone);
    assert_eq!(SceneCursor::Hand, screen.view.cursor());
    assert!(click(&mut screen, someone).is_none());
    assert_eq!(None, screen.view.lesson());
    assert!(!screen.view.end_lesson());
    wait(&mut screen, 1000);
    assert!(matches!(click(&mut screen, someone), Some(SceneEvent::SessionClicked(Some(_), _))));

    screen.view.teach("Something else");
    wait(&mut screen, 14_000);
    assert_eq!(Some("Something else"), screen.view.lesson());
    wait(&mut screen, 2000);
    assert_eq!(None, screen.view.lesson());
}
