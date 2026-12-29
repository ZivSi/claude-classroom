//! Who is on the way between the tables and the sofa.

use super::SceneView;
use crate::floor_plan::Which;
use crate::iso::P3;
use crate::walk::{Errand, Walk};
use crate::{lounge, path_finder};
use classroom_core::{Session, SessionStatus, Time};
use classroom_gfx::{Instant, Point, Rect};
use std::sync::Arc;

impl SceneView {
    /// `newcomers`: who has a new place on the sofa, and which. `exits`: where they get up.
    pub(super) fn send_to_sofa(&mut self, newcomers: Vec<(Arc<Session>, usize)>, exits: &[(&str, P3, P3)], calm: bool, time: f64) {
        for (session, spot) in newcomers {
            // Whoever is on their feet, such as at the whiteboard, goes from there and not from their chair.
            let walk = self.walks.iter().position(|w| w.session.key() == session.key()).map(|i| self.walks.remove(i));
            if calm {
                continue;
            }
            let Some((_, chair, behind)) = exits.iter().copied().find(|e| e.0 == session.key()) else { continue };
            let goal = self.in_room(Which::Sofa, lounge::SPOTS[spot].approach);
            let figure = self.cast.figure(&session, "");
            let mut walk = match walk.and_then(|w| w.is_on_its_way(time)) {
                Some((at, size)) => Walk::new(session, figure, path_finder::find(at, goal, &self.furniture()), spot, false, time, size).without_rising(),
                None => {
                    let mut path = vec![chair];
                    path.extend(path_finder::find(behind, goal, &self.furniture()));
                    Walk::new(session, figure, path, spot, false, time, 1.0)
                }
            };
            if let Some(sofa) = &mut self.sofa {
                walk.wait_until(sofa.free_at());
                sofa.expect(walk.session.key());
            }
            self.walks.push(walk);
            self.reroute = true;
        }
    }

    /// Whoever was on the sofa, or on the way there, goes back to work. `spots`: who was on the sofa, and where.
    pub(super) fn call_back(&mut self, sessions: &[Arc<Session>], spots: &[(&str, usize)], now: Time, time: f64) {
        for session in sessions {
            let key = session.key();
            if let Some(sofa) = &mut self.sofa {
                sofa.get_up(key);
            }
            let walk = self.walks.iter().position(|w| !w.back && w.session.key() == key).map(|i| self.walks.remove(i));
            let sat = spots.iter().find(|s| s.0 == key).map(|s| s.1);
            let Some(spot) = walk.as_ref().map(|w| w.spot).or(sat) else { continue };
            // A question should be seen at once.
            if session.status_at(now) != SessionStatus::Working {
                continue;
            }
            let Some((table, (chair, behind))) = self.way_out(key) else { continue };
            let (at, size) = match &walk {
                Some(walk) => {
                    let (at, size, _) = walk.position(time);
                    (at, size.max(lounge::SIZE + 0.01))
                }
                None => (self.in_room(Which::Sofa, lounge::SPOTS[spot].approach), lounge::SIZE),
            };
            let mut path = path_finder::find(at, self.in_room(table, behind), &self.furniture());
            path.push(self.in_room(table, chair));
            let figure = self.cast.figure(session, "");
            let back = Walk::new(session.clone(), figure, path, spot, true, time, size);
            // In serious mode, it was on its way out of the room.
            self.walks.push(if self.is_serious { back.without_rising() } else { back });
            self.reroute = true;
        }
    }

    /// Those on the way to the sofa may have to go to another place there now.
    pub(super) fn follow_seats(&mut self, time: f64) {
        let Some(sofa) = &self.sofa else { return };
        let going = self.walks.iter().enumerate().filter(|(_, w)| !w.back && !w.is_jumping(time));
        let late: Vec<(usize, usize)> =
            going.filter_map(|(i, w)| Some((i, sofa.spot_of(w.session.key()).filter(|spot| *spot != w.spot)?))).collect();
        if late.is_empty() {
            return;
        }
        let free_at = sofa.free_at();
        let furniture = self.furniture();
        let mut walks = std::mem::take(&mut self.walks);
        for (i, spot) in late {
            let walk = &mut walks[i];
            walk.spot = spot;
            let session = walk.session.clone();
            walk.take_another_way(time, &|from| self.find_way(session.key(), spot, false, from.unwrap_or_default(), from.is_some(), &furniture));
            walk.wait_until(free_at);
        }
        self.walks = walks;
    }

    /// Whoever is walking has to get around what moves. Not in every picture, because it takes a while to find a way.
    pub(super) fn reroute_walks(&mut self, growing: bool) {
        let now = self.ticks();
        if self.walks.is_empty() {
            self.reroute = false;
        } else if (growing || self.reroute) && now >= self.next_route {
            let started = Instant::now();
            let time = self.seconds();
            let furniture = self.furniture();
            let mut walks = std::mem::take(&mut self.walks);
            for walk in &mut walks {
                if walk.errand == Errand::ToBoard {
                    let key = walk.session.key().to_owned();
                    walk.take_another_way(time, &|from| self.way_to_board(&key, from, &furniture));
                    continue;
                }
                if walk.leaves {
                    let key = walk.session.key().to_owned();
                    walk.take_another_way(time, &|from| self.way_outside(&key, from, &furniture));
                    continue;
                }
                let (session, spot, back, here) = (walk.session.clone(), walk.spot, walk.back, walk.position(time).0);
                walk.take_another_way(time, &|from| self.find_way(session.key(), spot, back, from.unwrap_or(here), from.is_some(), &furniture));
            }
            self.walks = walks;
            self.reroute = growing; // Once more when everything has come to rest
            let took = started.elapsed().as_millis() as i64;
            self.next_route = now + took + (8 * took).max(120);
        }
    }

    /// All furniture stands elsewhere now. Whoever is on the way has come just as far on the new way.
    pub(super) fn move_walks(&mut self) {
        let time = self.seconds();
        let furniture = self.furniture();
        for mut walk in std::mem::take(&mut self.walks) {
            let key = walk.session.key().to_owned();
            if walk.errand != Errand::None || self.is_serious && walk.back {
                continue; // It sits at its table again.
            }
            if walk.leaves {
                walk.restart_on(time, self.way_outside(&key, None, &furniture));
                self.walks.push(walk);
                continue;
            }
            if self.way_out(&key).is_some() {
                if let (Some(spot), false) = (self.sofa.as_ref().and_then(|s| s.spot_of(&key)), walk.back) {
                    walk.spot = spot;
                }
                walk.restart_on(time, self.find_way(&key, walk.spot, walk.back, P3::default(), false, &furniture));
                self.walks.push(walk);
            } else if let (Some(sofa), false) = (&mut self.sofa, walk.back) {
                sofa.land(&key, 0.0); // Without a chair there is no whole way.
            }
        }
        self.mark_walkers();
    }

    pub(super) fn finish_walks(&mut self, time: f64) {
        for i in (0..self.walks.len()).rev() {
            if !self.walks[i].is_over(time) {
                continue;
            }
            let walk = self.walks.remove(i);
            if walk.back {
                for table in &mut self.tables {
                    let state = table.state_mut();
                    state.walking.remove(walk.session.key());
                    state.strolls.take_if(|key| *key == walk.session.key());
                }
            } else if let Some(sofa) = &mut self.sofa {
                sofa.land(walk.session.key(), time);
            }
        }
    }

    /// Whoever walks into one of the controllers beside the sofa kicks it.
    pub(super) fn kick_controllers(&mut self, time: f64) {
        const JUST_NOW: f64 = 0.03;
        if self.sofa.is_none() {
            return;
        }
        let corner = self.in_room(Which::Sofa, P3::default());
        let feet: Vec<(P3, P3)> = self.walks.iter().map(|w| {
            let at = w.position(time).0;
            (at - corner, (at - w.position(time - JUST_NOW).0) * (1.0 / JUST_NOW))
        }).collect();
        if let Some(sofa) = &mut self.sofa {
            sofa.play(time, &feet);
        }
    }

    /// The table where someone has a chair, the chair, and the place behind it.
    pub(super) fn way_out(&self, key: &str) -> Option<(Which, (P3, P3))> {
        self.tables.iter().enumerate().find_map(|(i, t)| Some((Which::Table(i), t.way_out(key)?)))
    }

    /// For the order of drawing: whoever gets up or sits down is in front of the back of their chair until they have passed it.
    pub(super) fn beside_chair(&self, key: &str, at: P3) -> P3 {
        const BACK: f64 = 24.0;
        let Some((table, (chair, behind))) = self.way_out(key) else { return at };
        let (way, from) = ((behind - chair).unit(), at - self.in_room(table, chair));
        let (gone, whole) = (from.dot(way), from.dot(from));
        if (-1.0..BACK * 2.0).contains(&gone) && whole - gone * gone < 25.0 { at - way * BACK } else { at }
    }

    /// Where in the room someone gets up who sits at a table.
    pub(super) fn exit<'a>(&self, key: &'a str) -> Option<(&'a str, P3, P3)> {
        let sits = self.tables.iter().flat_map(|t| t.seats()).any(|s| s.session.key() == key);
        let (table, (chair, behind)) = self.way_out(key).filter(|_| sits)?;
        Some((key, self.in_room(table, chair), self.in_room(table, behind)))
    }

    /// The way to the sofa or back to the chair. `here`: where someone is now. `started`: whether they have left their place.
    fn find_way(&self, key: &str, spot: usize, back: bool, here: P3, started: bool, furniture: &[Rect]) -> Vec<P3> {
        let approach = self.in_room(Which::Sofa, lounge::SPOTS[spot].approach);
        let Some((table, (chair, behind))) = self.way_out(key) else { return path_finder::find(here, approach, furniture) };
        let (chair, behind) = (self.in_room(table, chair), self.in_room(table, behind));
        let mut way = Vec::new();
        if back {
            way = path_finder::find(if started { here } else { approach }, behind, furniture);
            way.push(chair);
        } else if started {
            way = path_finder::find(here, approach, furniture);
        } else {
            way.push(chair);
            way.extend(path_finder::find(behind, approach, furniture));
        }
        way
    }

    /// Everything one can bump into.
    pub(super) fn furniture(&self) -> Vec<Rect> {
        let mut all = Vec::new();
        for (_, place, floor) in self.places() {
            let corner = floor - place.center();
            all.extend(place.footprints().iter().map(|f| f.translate(Point::new(corner.x, corner.y))));
        }
        all
    }
}
