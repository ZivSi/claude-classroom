//! Long made-up days in which anything happens at any moment, above all to those who make a call or are at the whiteboard.

use super::*;
use crate::pastime::mix;
use crate::walk::Errand;
use classroom_core::{SubAgent, HOUR};
use classroom_gfx::Surface;

pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn below(&mut self, count: usize) -> usize {
        self.0 += 1;
        (mix(self.0) >> 7) as usize % count.max(1)
    }
}

fn session(i: usize, account: usize, now: Time) -> Session {
    let action = ["", "read main.rs", "cargo test"][i % 3].into();
    Session { session_id: format!("s{i}"), account_id: format!("a{account}"), action, status: SessionStatus::Working, goal: "Speed up moves".into(), first_seen: now + i as i64, ..Session::default() }
}

#[test]
fn nobody_gets_stuck_or_lost_in_long_days() {
    use SessionStatus::{Failed, Finished, Gone, Idle, NeedsYou, Working};
    let (mut visits, mut calls) = (0, 0);
    for day in 0..8 {
        let mut dice = Dice(day * 1_000_003);
        let (start, mut ticks) = (1_800_000_000_000 + day as i64 * 7 * HOUR, 0);
        let mut view = SceneView::new();
        view.set_time(0, start);
        view.resize(Size::new(1250.0, 800.0), 0.4);
        let (mut count, tables) = ([1, 2, 12, 45][day as usize % 4], 1 + dice.below(3));
        let mut all: Vec<Session> = (0..count).map(|i| session(i, i % tables, start)).collect();
        let mut sofa: Vec<Session> = Vec::new();
        let mut surface = Surface::new();
        let mut callers: Vec<String> = Vec::new();
        // Who is on the way to the board or back, and for how many milliseconds, without those in which somebody looks at them.
        let mut visit = (String::new(), 0);
        for frame in 0..5000 {
            let ms = if dice.below(4000) == 0 { 7 * HOUR } else { [16, 33, 50, 50, 100, 200][dice.below(6)] };
            ticks += ms;
            let now = start + ticks;
            view.set_time(ticks, now);
            all.iter_mut().for_each(|s| (s.last_seen, s.last_sent_at) = (now, now));
            if frame == 0 || dice.below(60) == 0 {
                // Often it is about somebody who does something.
                let busy = view.writer().map(|w| w.0).or(callers.first().map(|c| &**c)).filter(|_| dice.below(2) == 0);
                let who = busy.and_then(|key| all.iter().position(|s| s.key() == key)).unwrap_or_else(|| dice.below(all.len()));
                let at = Point::new(dice.below(1250) as f64, dice.below(800) as f64);
                match dice.below(16) {
                    0..=2 if !all.is_empty() => all[who].status = [NeedsYou, Finished, Failed, Idle, Gone][dice.below(5)],
                    3..=6 => all.iter_mut().for_each(|s| s.status = Working),
                    7 if !all.is_empty() => sofa.insert(0, Session { status: Finished, completed_at: Some(now), ..all.remove(who) }),
                    8 if !sofa.is_empty() => all.push(Session { status: Working, completed_at: None, ..sofa.remove(0) }),
                    9 => {
                        count += 1;
                        all.push(session(count, dice.below(4), now));
                    }
                    10 if all.len() > 1 => drop(all.remove(who)),
                    11 if !all.is_empty() => {
                        all[who].agents = (0..dice.below(5)).map(|a| SubAgent { id: format!("a{a}"), name: String::new(), at: now, done: false }).collect();
                    }
                    12 => {
                        view.selected_key = all.get(who).filter(|_| dice.below(2) == 0).map(|s| s.key().to_owned());
                        view.teacher = (dice.below(2) == 0).then(|| "Look at this one.".into());
                    }
                    13 => view.resize([Size::new(500.0, 1000.0), Size::new(1500.0, 375.0), Size::new(150.0, 100.0), Size::new(1250.0, 800.0)][dice.below(4)], 0.4),
                    14 if dice.below(4) == 0 => view.set_characters(FigureTheme::ALL[dice.below(9)]),
                    14 if dice.below(4) == 0 => view.skip_ahead(),
                    15 => {
                        let turns = dice.below(2) == 0;
                        view.pointer_pressed(at, turns, false);
                        if turns {
                            view.pointer_moved(at + Point::new(dice.below(300) as f64, 0.0));
                        }
                        view.pointer_released(at, turns);
                    }
                    _ => view.wheel(at, dice.below(7) as f64 - 3.0),
                }
                let of = |all: &[Session]| all.iter().map(|s| Arc::new(s.clone())).collect::<Vec<_>>();
                view.set_sessions(&of(&all), &of(&sofa), &[]);
            }
            view.phone.when.is_wanted |= dice.below(400) == 0;
            view.board.when.is_wanted |= dice.below(400) == 0;
            view.draw(surface.begin(500, 320, 0.4));

            let (time, at) = (view.seconds(), format!("day {day}, picture {frame}"));
            assert!(view.walks.iter().filter(|w| w.errand != Errand::None).count() <= 1, "{at}: two at the board");
            for walk in &view.walks {
                let (place, size, heading) = walk.position(time);
                assert!([place.x, place.y, size, heading].iter().all(|n| n.is_finite()), "{at}");
            }
            let frame = view.frame.unwrap_or_default();
            assert!([view.zoom, view.pan.x, view.pan.y, frame.scale, frame.center.x, frame.center.y].iter().all(|n| n.is_finite()), "{at}");
            for table in &view.tables {
                let state = table.state();
                assert!(state.walking.iter().all(|key| view.walks.iter().any(|w| w.session.key() == key)), "{at}: an empty chair, and nobody walks");
                assert!(state.strolls.as_deref().is_none_or(|key| view.writer().is_some_and(|w| w.0 == key)), "{at}: a label is lost");
            }
            let on_phone = || view.tables.iter().flat_map(|t| t.seats().iter().map(move |s| (t, s))).filter(|(_, s)| s.figure.phone.get().is_some());
            assert!(on_phone().all(|(t, s)| t.is_here(s) && s.session.status_at(now) == Working), "{at}: no time for a call");
            let now_on: Vec<_> = on_phone().map(|(_, s)| s).collect();
            assert!(now_on.len() <= 2, "{at}");
            if let ([a, b], true) = (&now_on[..], callers.is_empty()) {
                calls += 1;
                assert!(!a.has_crew && !b.has_crew, "{at}");
                assert!(a.session.account_id != b.session.account_id || a.number.abs_diff(b.number) != 2, "{at}: they sit beside each other");
            }
            callers = now_on.iter().map(|s| s.session.key().to_owned()).collect();
            let is_held = view.walks.iter().any(|w| w.is_held());
            match view.writer() {
                Some((key, _)) if visit.0 == key => visit.1 += if is_held { 0 } else { ms.min(200) },
                Some((key, _)) => (visits, visit) = (visits + 1, (key.to_owned(), 0)),
                None => visit = Default::default(),
            }
            assert!(visit.1 < 120_000, "{at}: it never comes back");
        }
    }
    assert!(visits > 30 && calls > 15, "{visits} {calls}");
}
