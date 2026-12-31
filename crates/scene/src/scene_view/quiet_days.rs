//! Tests of serious mode.

use super::days::Dice;
use super::*;
use crate::figure::Figure;
use crate::walk::Errand;
use classroom_core::{SECOND, HOUR};
use classroom_gfx::Surface;
use SessionStatus::{Finished, Gone, Idle, NeedsYou, Working};

const START: Time = 1_800_000_000_000;

fn session(i: usize, account: usize, status: SessionStatus) -> Arc<Session> {
    let completed_at = (status == Finished).then_some(START);
    Arc::new(Session { session_id: format!("s{i}"), account_id: format!("a{account}"), status, completed_at, first_seen: START + i as i64, last_seen: START, last_sent_at: START, ..Session::default() })
}

struct Room {
    view: SceneView,
    surface: Surface,
    ticks: i64,
}

impl Room {
    fn new(is_serious: bool, tables: &[Arc<Session>], resting: &[Arc<Session>]) -> Room {
        let mut view = SceneView::new();
        view.serious = is_serious;
        view.set_characters(FigureTheme::Robots); // Only those with hands wave and give high fives.
        view.set_time(0, START);
        view.resize(Size::new(1250.0, 800.0), 0.4);
        view.set_sessions(tables, resting, &[]);
        let mut room = Room { view, surface: Surface::new(), ticks: 0 };
        room.wait(2000);
        room
    }

    fn wait(&mut self, ms: i64) {
        for _ in 0..ms / 50 {
            self.ticks += 50;
            self.view.set_time(self.ticks, START + self.ticks);
            self.view.draw(self.surface.begin(500, 320, 0.4));
        }
    }

    fn pixels(&mut self) -> Vec<u32> {
        let mut pixels = vec![0; 500 * 320];
        self.view.draw(self.surface.begin(500, 320, 0.4));
        self.surface.finish(&mut pixels, true);
        pixels
    }

    /// Everything that can be clicked.
    fn clicks(&mut self) -> Vec<SceneEvent> {
        let mut found = Vec::new();
        for i in 0..63 * 40 {
            self.ticks += 451; // Never a double-click
            self.view.set_time(self.ticks, START + 2000);
            let at = Point::new((i % 63) as f64 * 20.0, (i / 63) as f64 * 20.0);
            self.view.pointer_pressed(at, false, false);
            found.extend(self.view.pointer_released(at, false));
        }
        found
    }
}

#[test]
fn there_is_no_sofa_and_nothing_of_those_who_rest() {
    let tables: Vec<_> = (0..6).map(|i| session(i, i % 2, if i == 1 { Finished } else { Working })).collect();
    let resting: Vec<_> = (10..14).map(|i| session(i, i % 2, Finished)).collect();
    let mut room = Room::new(true, &tables, &resting);
    assert!(room.view.sofa.is_none() && room.view.sleepers().is_empty() && room.view.walks.is_empty());
    assert!(room.view.plan.iter().all(|p| p.0 != Which::Sofa));
    assert!(room.view.plan.iter().any(|p| p.0 == Which::Board), "the whiteboard stays");
    let next = |of: &Session, forward| room.view.neighbour(of.key(), &resting, forward);
    assert!(tables.iter().all(|of| [true, false].iter().all(|f| next(of, *f).is_some_and(|s| tables.iter().any(|t| t.key() == s)))));
    // Neither the plates nor anything else tell of them.
    assert!(room.pixels() == Room::new(true, &tables, &[]).pixels());
    for event in room.clicks() {
        match event {
            SceneEvent::SofaClicked => panic!("there is no sofa"),
            SceneEvent::SessionClicked(Some(s), _) => assert!(tables.iter().any(|t| t.key() == s.key())),
            _ => {}
        }
    }
    // Nobody at a table: an empty room.
    let room = Room::new(true, &[], &resting);
    assert!(room.view.sofa.is_none() && room.view.next_frame().is_none());
}

#[test]
fn whoever_is_removed_walks_out_and_is_gone() {
    let all: Vec<_> = (0..5).map(|i| session(i, 0, if i == 2 { Finished } else { Working })).collect();
    let without: Vec<_> = all.iter().filter(|s| s.key() != all[2].key()).cloned().collect();
    // The page names nobody, or tells who would rest.
    for resting in [&[][..], &all[2..3]] {
        let mut room = Room::new(true, &all, &[]);
        room.wait(5000);
        assert!(room.view.walks.is_empty(), "it stays until it is removed");
        room.view.set_sessions(&without, resting, &[]);
        assert!(room.view.walks.len() == 1 && room.view.walks[0].leaves && room.view.has(all[2].key()));
        let (mut last, mut shown) = (None::<P3>, 1.0);
        for _ in 0..400 {
            room.wait(50);
            let Some(walk) = room.view.walks.first() else { break };
            let (time, (at, size, _)) = (room.view.seconds(), walk.position(room.view.seconds()));
            assert!(size == 1.0 && !walk.is_jumping(time) && walk.shown(time) <= shown + 1e-9);
            assert!(last.is_none_or(|l| (at - l).dot(at - l).sqrt() < 10.0), "it jumps");
            (last, shown) = (Some(at), walk.shown(time));
        }
        assert!(room.view.walks.is_empty() && shown < 0.2 && !room.view.has(all[2].key()));
        assert_eq!(4, room.view.tables[0].seats().len(), "its chair is gone too");
    }
}

#[test]
fn whoever_leaves_stops_for_a_click_and_comes_back_for_work() {
    let all: Vec<_> = (0..3).map(|i| session(i, 0, if i == 1 { Finished } else { Working })).collect();
    let without = [all[0].clone(), all[2].clone()];
    let mut room = Room::new(true, &all, &[]);
    room.view.set_sessions(&without, &[], &[]);
    room.wait(1500);
    // Found with the mouse, while no time goes by. The page has no card for it, so nobody is selected.
    let is_it = |e: Option<SceneEvent>| matches!(e, Some(SceneEvent::SessionClicked(Some(s), _)) if s.key() == all[1].key());
    let before = room.view.walks[0].position(room.view.seconds()).0;
    let hit = (0..125 * 80).any(|i| {
        let at = Point::new((i % 125) as f64 * 10.0, (i / 125) as f64 * 10.0);
        room.view.pointer_pressed(at, false, false);
        is_it(room.view.pointer_released(at, false))
    });
    assert!(hit);
    room.wait(2500);
    let after = room.view.walks[0].position(room.view.seconds()).0;
    assert!((after - before).dot(after - before) < 1.0);
    room.wait(1500);
    let later = room.view.walks[0].position(room.view.seconds()).0;
    assert!((later - before).dot(later - before) > 100.0, "it goes on by itself");
    let working = [all[0].clone(), session(1, 0, Working), all[2].clone()];
    room.view.set_sessions(&working, &[], &[]);
    assert!(room.view.walks.iter().all(|w| w.back && !w.leaves));
    room.wait(8000);
    assert!(room.view.walks.is_empty() && room.view.tables[0].state().walking.is_empty() && room.view.tables[0].seats().len() == 3);
    // Others are just gone.
    room.view.set_sessions(&without, &[], &[]);
    assert!(room.view.walks.is_empty());
}

#[test]
fn nobody_waves_or_gives_a_high_five() {
    let status = |s: SessionStatus| -> Vec<_> { (0..4).map(|i| session(i, 0, s)).collect() };
    for is_serious in [false, true] {
        let mut room = Room::new(is_serious, &status(Working), &[]);
        room.view.set_sessions(&status(Finished), &[], &[]);
        let (mut waves, mut fives) = (false, false);
        for _ in 0..200 {
            room.wait(50);
            let (time, table) = (room.view.seconds(), &room.view.tables[0]);
            waves |= table.seats().iter().any(|s| s.figure.wave(Finished, time) > 0.0);
            fives |= table.state().together.borrow().is_high_five();
        }
        assert_eq!((!is_serious, !is_serious), (waves, fives));
        // Whoever needs the person is still in the light.
        room.view.selected_key = Some("s1".into());
        room.view.teacher = Some("Look at this one.".into());
        room.view.set_sessions(&[session(0, 0, Working), session(1, 0, NeedsYou)], &[], &[]);
        let mut greets = 0.0f64;
        for _ in 0..60 {
            room.wait(50);
            greets = greets.max(crate::spotlight::greeting(&room.view.tables[0].seats()[1].session));
        }
        assert!(crate::spotlight::level(&room.view.tables[0].seats()[1].session) > 0.9);
        assert_eq!(!is_serious, greets > 0.0);
    }
}

#[test]
fn who_has_no_hands_gives_no_high_five() {
    let status = |s: SessionStatus| -> Vec<_> { (0..4).map(|i| session(i, 0, s)).collect() };
    let mut room = Room::new(false, &status(Working), &[]);
    room.view.set_characters(FigureTheme::Cubes);
    room.view.set_sessions(&status(Working), &[], &[]);
    room.view.set_sessions(&status(Finished), &[], &[]);
    for _ in 0..340 {
        room.wait(50);
        assert!(!room.view.tables[0].state().together.borrow().is_high_five());
    }
}

#[test]
fn a_high_five_ends_when_serious_mode_begins() {
    let status = |s: SessionStatus| -> Vec<_> { (0..4).map(|i| session(i, 0, s)).collect() };
    for later in [100, 500, 1500, 3000, 4500] {
        let mut room = Room::new(false, &status(Working), &[]);
        room.view.set_sessions(&status(Finished), &[], &[]);
        for _ in 0..200 {
            room.wait(50);
            if room.view.tables[0].state().together.borrow().is_high_five() {
                break;
            }
        }
        assert!(room.view.tables[0].state().together.borrow().is_high_five());
        room.wait(later);
        room.view.serious = true;
        room.wait(1000);
        assert!(!room.view.tables[0].state().together.borrow().is_high_five(), "{later}");
    }
}

#[test]
fn the_sofa_goes_and_comes_back_with_those_who_rest() {
    let tables: Vec<_> = (0..4).map(|i| session(i, 0, Working)).collect();
    let resting: Vec<_> = (10..13).map(|i| session(i, 0, Idle)).collect();
    let mut room = Room::new(false, &tables, &resting);
    room.wait(3000);
    // Somebody on the sofa is selected, and the view is close to them.
    room.view.selected_key = Some(resting[0].key().to_owned());
    room.wait(3000);
    assert!(room.view.anchor.is_some());
    room.view.serious = true;
    assert!(room.view.next_frame().is_some());
    room.wait(4000);
    assert!(room.view.sofa.is_none() && room.view.zoom == 1.0 && room.view.anchor.is_none() && room.view.shown_key().is_none());
    room.view.selected_key = None;
    room.view.serious = false;
    room.wait(4000);
    assert!(room.view.sleepers().len() == 3 && room.view.walks.is_empty() && room.view.plan.iter().any(|p| p.0 == Which::Sofa));
}

#[test]
fn without_a_sofa_everything_else_stays_as_it_is() {
    let tables: Vec<_> = (0..4).map(|i| session(i, 0, Working)).collect();
    let mut room = Room::new(false, &tables, &[session(10, 0, Finished)]);
    room.view.no_sofa = true;
    room.wait(4000);
    assert!(room.view.sofa.is_none() && !room.view.is_serious && room.view.calm == 0.0 && room.view.plan.iter().all(|p| p.0 != Which::Sofa));
    // Serious mode comes and goes, and the sofa does not.
    for serious in [true, false] {
        room.view.serious = serious;
        room.wait(3000);
        assert!(room.view.sofa.is_none() && room.view.calm == f64::from(u8::from(serious)));
    }
    room.view.no_sofa = false;
    room.wait(3000);
    assert_eq!(1, room.view.sleepers().len());
}

/// No figure has to have legs for this.
#[test]
fn everybody_can_be_drawn_on_the_way_out() {
    for theme in FigureTheme::ALL {
        let figure = Figure::create(theme, "s");
        let mut surface = Surface::new();
        for level in [0.0, 0.5, 1.0] {
            crate::serious::set_level(level);
            for i in 0..16 {
                figure.draw_walking(surface.begin(200, 200, 1.0), Camera::new(i as f64 * 0.4), i as f64 * 7.0, 1.0, 1.0, 1.0, i % 5 == 0);
            }
        }
    }
    crate::serious::set_level(0.0);
}

#[test]
fn it_can_be_switched_at_any_moment() {
    let mut left = 0;
    for day in 0..6 {
        let mut dice = Dice(day * 7_000_003 + 5);
        let mut room = Room::new(day % 2 == 0, &[], &[]);
        let (mut all, mut sofa): (Sessions, Sessions) = ((0..[2, 9, 20][day as usize % 3]).map(|i| session(i, i % 3, Working)).collect(), Vec::new());
        let mut count = all.len();
        // For how long each has been walking out without somebody who looks at it.
        let mut ways: std::collections::HashMap<String, i64> = Default::default();
        for frame in 0..3000 {
            let ms = if dice.below(3000) == 0 { 7 * HOUR } else { [16, 50, 100, 200][dice.below(4)] };
            room.ticks += ms;
            let now = START + room.ticks;
            let view = &mut room.view;
            view.set_time(room.ticks, now);
            if frame == 0 || dice.below(30) == 0 {
                let who = dice.below(all.len());
                let at = Point::new(dice.below(1250) as f64, dice.below(800) as f64);
                let with = |s: &Arc<Session>, status| Arc::new(Session { status, completed_at: (status == Finished).then_some(now), last_seen: now, last_sent_at: now, ..(**s).clone() });
                match dice.below(14) {
                    0 | 1 => view.serious = !view.serious,
                    2 => view.no_sofa = !view.no_sofa,
                    3 | 4 if !all.is_empty() => all[who] = with(&all[who], [NeedsYou, Finished, Finished, Idle, Gone][dice.below(5)]),
                    5 | 6 if !all.is_empty() => {
                        let one = with(&all.remove(who), Finished);
                        // It is on the table as finished first.
                        view.set_sessions(&[&all[..], std::slice::from_ref(&one)].concat(), &sofa, &[]);
                        sofa.insert(0, one);
                    }
                    7 if !sofa.is_empty() => all.push(with(&sofa.remove(0), Working)),
                    8 => {
                        count += 1;
                        all.push(with(&session(count, dice.below(3), Working), Working));
                    }
                    9 => view.selected_key = all.iter().chain(&sofa).nth(dice.below(12)).map(|s| s.key().to_owned()),
                    10 => view.resize([Size::new(500.0, 1000.0), Size::new(1500.0, 375.0), Size::new(150.0, 100.0), Size::new(1250.0, 800.0)][dice.below(4)], 0.4),
                    11 => {
                        let turns = dice.below(2) == 0;
                        view.pointer_pressed(at, turns, false);
                        view.pointer_moved(at + Point::new(dice.below(300) as f64, 0.0));
                        view.pointer_released(at, turns);
                    }
                    12 => view.teacher = (dice.below(2) == 0).then(|| "Look at this one.".into()),
                    _ => view.wheel(at, dice.below(7) as f64 - 3.0),
                }
                // Often the page only sets the switch, and it sends nobody who rests in serious mode.
                if dice.below(3) > 0 {
                    let rest: &[Arc<Session>] = if (view.serious || view.no_sofa) && dice.below(2) == 0 { &[] } else { &sofa };
                    view.set_sessions(&all, rest, &[]);
                }
            }
            view.draw(room.surface.begin(500, 320, 0.4));

            let (time, at) = (view.seconds(), format!("day {day}, picture {frame}"));
            assert_eq!((view.serious, view.serious || view.no_sofa), (view.is_serious, view.is_bare), "{at}");
            assert!((0.0..=1.0).contains(&view.calm), "{at}");
            let frame = view.frame.unwrap_or_default();
            assert!([view.zoom, view.pan.x, view.pan.y, frame.scale, frame.center.x, frame.center.y].iter().all(|n| n.is_finite()), "{at}");
            if view.is_bare {
                assert!(view.sofa.is_none() && view.anchor.as_ref().is_none_or(|a| a.account.is_some()), "{at}");
                assert!(view.plan.iter().all(|p| p.0 != Which::Sofa), "{at}");
                assert!(view.walks.iter().all(|w| w.back || w.leaves || w.errand != Errand::None), "{at}: somebody walks to a sofa");
            } else {
                assert!(view.walks.iter().all(|w| !w.leaves), "{at}: somebody leaves");
            }
            for walk in &view.walks {
                let (place, size, heading) = walk.position(time);
                assert!([place.x, place.y, size, heading, walk.shown(time)].iter().all(|n| n.is_finite()), "{at}");
            }
            for table in &view.tables {
                assert!(table.state().walking.iter().all(|key| view.walks.iter().any(|w| w.session.key() == key)), "{at}: an empty chair, and nobody walks");
            }
            ways.retain(|key, _| view.walks.iter().any(|w| w.leaves && w.session.key() == key));
            for walk in view.walks.iter().filter(|w| w.leaves) {
                let way = ways.entry(walk.session.key().to_owned()).or_insert_with(|| {
                    left += 1;
                    0
                });
                *way += if walk.is_held() { 0 } else { ms.min(200) };
                assert!(*way < 120 * SECOND, "{at}: it never leaves");
            }
        }
        // Without it, everybody is where they belong again.
        (room.view.serious, room.view.no_sofa) = (false, false);
        room.view.resize(Size::new(1250.0, 800.0), 0.4);
        room.view.selected_key = None;
        room.view.set_sessions(&all, &sofa, &[]);
        room.wait(30_000);
        assert_eq!(sofa.len().min(lounge::PLACES), room.view.sleepers().len(), "day {day}");
        assert_eq!(all.len(), room.view.tables.iter().map(|t| t.seats().len()).sum::<usize>());
    }
    assert!(left > 15, "{left}");
}
