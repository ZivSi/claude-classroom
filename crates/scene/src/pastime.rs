//! When somebody makes a phone call (`phone.rs`) or goes to the whiteboard (`whiteboard.rs`), and who. All of it follows from the time of
//! day and the sessions, so every window shows the same.

use crate::account_table::Seat;
use crate::spotlight;
use classroom_core::{Session, SessionStatus, Time, MINUTE, SECOND};

/// So much later or earlier it can be, and for so long somebody may still be found for it: longer than a call takes, because
/// the one whose turn it is at the board may be on the phone. Nobody catches up on what was missed.
const SPREAD: u64 = MINUTE as u64;
const CHANCE: i64 = 20 * SECOND;

pub(crate) struct Pastime {
    every: i64,
    /// The last round in which it happened.
    round: i64,
    /// For tests and pictures: right now.
    pub is_wanted: bool,
}

impl Pastime {
    /// About every so many milliseconds.
    pub const fn new(every: i64) -> Pastime {
        Pastime { every, round: 0, is_wanted: false }
    }

    /// A number that decides everything about it, if it is time.
    pub fn is_due(&self, now: Time) -> Option<u64> {
        let round = now.div_euclid(self.every);
        let seed = mix(round as u64 ^ self.every as u64);
        let late = now.rem_euclid(self.every) - (seed % SPREAD) as i64;
        (self.is_wanted || round != self.round && (0..CHANCE).contains(&late)).then_some(seed)
    }

    pub fn begin(&mut self, now: Time) {
        (self.round, self.is_wanted) = (now.div_euclid(self.every), false);
    }
}

/// The same number every time, and a very different one for the next.
pub(crate) fn mix(n: u64) -> u64 {
    let n = (n ^ (n >> 30)).wrapping_add(0x9E37_79B9_7F4A_7C15).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ (n >> 31)
}

/// The place of someone in the lottery.
pub(crate) fn lot(seed: u64, key: &str) -> u64 {
    key.bytes().fold(seed, |n, b| mix(n ^ u64::from(b)))
}

/// Whoever only works.
pub(crate) fn is_in_plain_work(seat: &Seat, now: Time) -> bool {
    stays_in_plain_work(&seat.session, now) && !seat.has_crew
}

/// The same for somebody who is at it already.
pub(crate) fn stays_in_plain_work(session: &Session, now: Time) -> bool {
    has_time_to_end_it(session, now) && !has_other_work(session, now)
}

/// Whoever has something else to do ends a call or a visit at once, but not in one jump, except when the person is waiting for them.
pub(crate) fn has_time_to_end_it(session: &Session, now: Time) -> bool {
    session.status_at(now) == SessionStatus::Working && !spotlight::is_on(session)
}

/// Whoever has something in their hands that they cannot leave alone: a test, or a plan.
pub(crate) fn has_other_work(session: &Session, now: Time) -> bool {
    session.is_testing(now) || session.is_planning(now) || session.waits
}
