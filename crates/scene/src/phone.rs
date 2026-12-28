//! Now and then one of those who work calls another one, who does not sit beside them. They talk in turns, and whoever listens nods or
//! shakes the head. There are no words, only the phones and small arcs of sound.

use crate::account_table::Seat;
use crate::figure::Figure;
use crate::iso::P3;
use crate::paint;
use crate::pastime::{has_time_to_end_it, lot, stays_in_plain_work, Pastime};
use crate::walk::smooth;
use classroom_core::{Time, MINUTE};
use classroom_gfx::{Brush, Canvas, Color, Geometry, Matrix, PathBuilder, Point, Rect};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

/// Seconds: to lift or put down a phone, until the other one hears it, and until they answer.
const LIFT: f64 = 0.6;
const RINGS: f64 = 0.8;
const ANSWERS: f64 = 2.6;
/// Nobody is called who sits nearer than that.
const NEAR: f64 = 200.0;

/// What whoever listens answers with the head.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Yes,
    No,
    /// One slow, small nod: go on, I am listening.
    Hm,
}

/// What one of the two does right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// 0: the phone is on the table, 1: at the head.
    pub up: f64,
    /// It rings on the table.
    pub rings: bool,
    pub talks: bool,
    /// How far the head is bent down for a yes, from 0 to 1.
    pub nod: f64,
    /// How far it is turned for a no, from -1 to 1.
    pub shake: f64,
}

struct Call {
    /// Who calls, and who is called.
    both: [(String, Rc<Figure>); 2],
    seed: u64,
    start: f64,
    /// They have put the phones down, or do so now.
    ends: f64,
}

pub(crate) struct Phone {
    pub when: Pastime,
    call: Option<Call>,
}

impl Phone {
    pub fn new() -> Phone {
        Phone { when: Pastime::new(3 * MINUTE), call: None }
    }

    /// Whether there is anything to do in this picture.
    pub fn is_busy(&self, now: Time) -> bool {
        self.call.is_some() || self.when.is_due(now).is_some()
    }

    /// `free`: who could make a call, where they are in the room, and whether they have a hand free right now.
    /// `all`: everybody at the tables.
    pub fn update<'a>(&mut self, free: &[(P3, &'a Seat, bool)], all: impl Iterator<Item = &'a Seat> + Clone, time: f64, now: Time) {
        if let (None, Some(seed)) = (&self.call, self.when.is_due(now)) {
            let Some([a, b]) = choose(free, seed) else { return };
            self.when.begin(now);
            let who = |s: &Seat| (s.session.key().to_owned(), s.figure.clone());
            // They talk for 6 to 12 seconds.
            self.call = Some(Call { both: [who(a), who(b)], seed, start: time, ends: time + ANSWERS + LIFT + 6.0 + (seed >> 8) as f64 % 7.0 });
        }
        let Some(call) = &mut self.call else { return };
        let goes_on = call.both.each_ref().map(|(key, figure)| {
            all.clone().find(|s| s.session.key() == key && Rc::ptr_eq(&s.figure, figure) && has_time_to_end_it(&s.session, now))
        });
        if !goes_on.iter().all(|s| s.is_some_and(|s| stays_in_plain_work(&s.session, now))) {
            // Whoever is needed or gone lets go of it at once. Whoever begins to test hangs up, and so does the other one.
            call.ends = call.ends.min(time);
        }
        for (i, (_, figure)) in call.both.iter().enumerate() {
            figure.phone.set(call.pose(i, time).filter(|_| goes_on[i].is_some()));
        }
        if time > call.ends + LIFT {
            self.call = None;
        }
    }
}

impl Call {
    fn pose(&self, who: usize, time: f64) -> Option<Pose> {
        let (t, left) = (time - self.start, self.ends + LIFT - time);
        let since = if who == 0 { t } else { t - ANSWERS };
        // From wherever the hand is when it is over.
        let longest = self.ends - self.start - if who == 0 { 0.0 } else { ANSWERS };
        let up = smooth((since.min(longest) / LIFT).clamp(0.0, 1.0)) * smooth((left / LIFT).clamp(0.0, 1.0));
        if left <= 0.0 {
            return None;
        }
        // Before it rings there is nothing to see yet, but whoever is called already has something to do.
        let mut pose = Pose { up, rings: who == 1 && (RINGS..ANSWERS).contains(&t) && time < self.ends, ..Pose::default() };
        let talk = t - ANSWERS - LIFT;
        if talk < 0.0 || time >= self.ends {
            return Some(pose);
        }
        // An even number of turns, so that both talk and both answer.
        let turns = (self.ends - self.start - ANSWERS - LIFT) / 1.7;
        let turns = (turns / 2.0).round().max(1.0) * 2.0;
        let turn = talk / (self.ends - self.start - ANSWERS - LIFT) * turns;
        let part = turn.fract();
        if turn as usize % 2 == who {
            pose.talks = part < 0.85;
            return Some(pose);
        }
        // The answer begins while the other one still talks. No two are alike: when it begins, how often, how fast and how far.
        let (answer, dice) = self.answer(turn as usize);
        let dice = |shift: u32| (dice >> shift) as f64 % 101.0 / 100.0;
        let seconds = talk / turn.max(1e-9) * part;
        let (times, one, far) = match answer {
            Answer::Yes => (2.0 + dice(8).round(), 0.36 + 0.08 * dice(16), 0.8 + 0.2 * dice(24)),
            Answer::No => (2.0, 0.44 + 0.14 * dice(16), 0.75 + 0.25 * dice(24)),
            Answer::Hm => (1.0, 0.75 + 0.2 * dice(16), 0.45 + 0.15 * dice(24)),
        };
        // It is over before their own turn.
        let length = (self.ends - self.start - ANSWERS - LIFT) / turns;
        let begins = (length - times * one - 0.02).max(0.0).min(0.1 + 0.35 * dice(32));
        let k = ((seconds - begins) / one.min((length - begins) / times)).clamp(0.0, times);
        // Every nod is smaller than the one before. The head comes to rest softly.
        match answer {
            Answer::No => pose.shake = (k * TAU).sin() * (k / times * PI).sin() * far,
            _ => pose.nod = (1.0 - (k * TAU).cos()) * 0.5 * far * (1.0 - 0.25 * k.floor().min(times - 1.0)),
        }
        Some(pose)
    }

    /// The answer in this turn, and a number for how it looks. The first two are a yes and a no.
    /// After that it is open, but nobody gives the answer that the other one has just given.
    fn answer(&self, turn: usize) -> (Answer, u64) {
        let dice = |turn: usize| lot(self.seed ^ turn as u64, "answer");
        let mut answer = if dice(0) >> 40 & 1 == 0 { Answer::Yes } else { Answer::No };
        for i in 1..=turn {
            let others = match answer {
                Answer::Yes => [Answer::No, Answer::Hm],
                Answer::No => [Answer::Yes, Answer::Hm],
                Answer::Hm => [Answer::Yes, Answer::No],
            };
            answer = others[if i == 1 { 0 } else { (dice(i) >> 40 & 1) as usize }];
        }
        (answer, dice(turn))
    }
}

/// Two who are not beside each other, the same two in every window: if one has no hand free, the call waits a moment.
fn choose<'a>(free: &[(P3, &'a Seat, bool)], seed: u64) -> Option<[&'a Seat; 2]> {
    let mut best: Option<(u64, [&Seat; 2], bool)> = None;
    for (at, a, now) in free {
        for (there, b, soon) in free {
            let way = *at - *there;
            // Places are counted along the table, also around a corner, and every other one is on the same side.
            let is_beside = a.number.abs_diff(b.number) == 2 && a.session.account_id == b.session.account_id;
            if a.session.key() == b.session.key() || is_beside || way.dot(way) < NEAR * NEAR {
                continue;
            }
            let lot = lot(lot(seed, a.session.key()), b.session.key());
            if best.is_none_or(|b| lot < b.0) {
                best = Some((lot, [a, b], *now && *soon));
            }
        }
    }
    best.filter(|b| b.2).map(|b| b.1)
}

thread_local! {
    /// Arcs of sound, to the right of the origin.
    static ARCS: [Geometry; 3] = [11.0, 18.0, 25.0].map(|r: f64| {
        let mut arc = PathBuilder::new();
        arc.begin(Point::new(r * 0.72, r * -0.7), false).quad_to(Point::new(r * 1.36, 0.0), Point::new(r * 0.72, r * 0.7)).end(false).build()
    });
}

/// `at`: the hand that holds it, or the table.
pub(crate) fn draw(c: &mut Canvas, at: Point, pose: &Pose, time: f64) {
    if !pose.rings && pose.up <= 0.0 {
        return;
    }
    // Upright at the head, and flat before that. On the table it trembles.
    let tilt = if pose.rings { 1.2 + (time * 60.0).sin() * 0.16 } else { 0.16 + (1.0 - pose.up) * 1.0 };
    let jump = if pose.rings { (time * 47.0).sin().abs() * 3.0 } else { 0.0 };
    c.with_transform(Matrix::rotate(tilt) * Matrix::translate(at.x, at.y - jump), |c| {
        c.rect(Color::hex("#2A2340"), Some(paint::pen(paint::WHITE, 2.0)), Rect::new(-8.0, -15.0, 16.0, 30.0), 4.5, 4.5);
        c.rect(Color::hex("#6FD3FF"), None, Rect::new(-4.8, -10.5, 9.6, 18.0), 1.5, 1.5);
    });
    if pose.rings || pose.talks {
        c.with_transform(Matrix::translate(at.x + 6.0, at.y - jump - 2.0), |c| {
            ARCS.with(|arcs| {
                for (i, arc) in arcs.iter().enumerate() {
                    // They leave one after the other.
                    let strength = 0.3 + 0.7 * (time * 9.0 - i as f64 * 1.3).sin().max(0.0);
                    c.with_opacity(strength, |c| c.geometry(Brush::None, Some(paint::round_pen(Color::hex("#B0186A"), 3.4)), arc));
                }
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::FigureTheme;

    #[test]
    fn both_talk_say_yes_and_no_and_nothing_leaps() {
        for seed in 0..40u64 {
            let who = || (String::new(), Rc::new(Figure::create(FigureTheme::Robots, "a")));
            let call = Call { both: [who(), who()], seed: seed << 4, start: 5.0, ends: 5.0 + ANSWERS + LIFT + 6.0 + seed as f64 % 7.0 };
            let all: Vec<[Pose; 2]> = (0..2000).map(|i| [0, 1].map(|who| call.pose(who, 5.0 + i as f64 / 100.0).unwrap_or_default())).collect();
            for who in 0..2 {
                assert!(all.iter().any(|p| p[who].talks) && all.iter().any(|p| p[who].nod > 0.4 || p[who].shake > 0.6));
                assert!(all.windows(2).all(|p| (p[0][who].up - p[1][who].up).abs() < 0.04 && (p[0][who].shake - p[1][who].shake).abs() < 0.2));
            }
            assert!(all.iter().all(|p| !(p[0].talks && p[1].talks) && !(p[0].rings)));
            assert!(all.iter().any(|p| p[1].rings && p[1].up == 0.0) && all[1999] == [Pose::default(); 2]);
            assert!(all.iter().flatten().any(|p| p.nod > 0.7) && all.iter().flatten().any(|p| p.shake > 0.6), "a yes and a no");
            // A nod has no edge at its top or its bottom.
            assert!(all.windows(3).all(|p| (0..2).all(|w| (p[0][w].nod - 2.0 * p[1][w].nod + p[2][w].nod).abs() < 0.03)), "{seed}");
        }
    }

    #[test]
    fn nobody_copies_the_answer_of_the_other_one() {
        let mut kinds = [0; 3];
        for seed in 0..300u64 {
            let who = || (String::new(), Rc::new(Figure::create(FigureTheme::Robots, "a")));
            let call = Call { both: [who(), who()], seed: lot(seed, "call"), start: 0.0, ends: 12.0 };
            let all: Vec<(Answer, u64)> = (0..8).map(|turn| call.answer(turn)).collect();
            assert!(all.windows(2).all(|a| a[0].0 != a[1].0 && a[0].1 != a[1].1));
            all.iter().for_each(|a| kinds[a.0 as usize] += 1);
        }
        assert!(kinds.iter().all(|n| *n > 400), "{kinds:?}");
    }
}
