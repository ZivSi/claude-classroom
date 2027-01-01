//! A Claude that was cut off in the middle of its work and can go on now: one message makes it pick up where it stopped.

use crate::productive::{advice_for_error, BROKE, STOPPED, USED_UP};
use crate::{time, Session, SessionStatus, Time, Worry, DAY, HOUR, MINUTE};
use std::sync::Arc;

pub(crate) const PICK_UP: &str = "Go on where you stopped. First check what is already done.";

impl Session {
    /// Offers that message while it can go on, and takes it back once that is over. Only the store does this, so the page need not know how.
    pub(crate) fn offer_to_go_on(session: &mut Arc<Session>, now: Time) {
        let is_open = |w: &&Worry| !w.is_over && w.task_sent_at == session.task_sent_at;
        let old = session.worry.as_ref().filter(is_open);
        let offer = session.cut_off(now);
        let is_offered = old.is_some_and(|w| w.say == PICK_UP);
        // What the teacher has seen at work helps more, but not after a stop.
        let has_other = old.is_some() && !is_offered && session.status == SessionStatus::Working;
        if offer.is_some() != is_offered && !(offer.is_some() && has_other) {
            let task_sent_at = session.task_sent_at;
            Arc::make_mut(session).worry = offer.map(|(head, seen)| Worry { head: head.into(), seen: seen.into(), say: PICK_UP.into(), task_sent_at, is_over: false });
        }
    }

    /// Why it can go on now: a few words and a sentence. Not while something of it still runs, or when it needs more from the person than that.
    fn cut_off(&self, now: Time) -> Option<(&'static str, &'static str)> {
        let is_settled = self.worry.as_ref().is_some_and(|w| w.is_over && w.say == PICK_UP && w.task_sent_at == self.task_sent_at);
        if is_settled || self.waits || self.for_others || !self.jobs.is_empty() || self.wish().is_some() || self.crew(now).next().is_some() {
            return None;
        }
        match self.status_at(now) {
            SessionStatus::Failed if self.questions.iter().all(|q| q.error.is_some()) => {
                let error = self.failure()?;
                let can = match advice_for_error(error) {
                    BROKE | STOPPED => true,
                    // The question has the clock of its computer.
                    USED_UP => resets_at(error, self.questions.last()?.at + (self.last_seen - self.last_sent_at)).is_some_and(|at| now >= at),
                    _ => false,
                };
                can.then_some(("It can go on", "It was stopped in the middle of its work."))
            }
            // Heartbeats only show that its program is there.
            SessionStatus::Working | SessionStatus::Quiet if (self.action_done || self.action.is_empty()) && now - self.last_seen > HOUR => {
                Some(("It seems cut off", "No step for over an hour, and nothing runs."))
            }
            _ => None,
        }
    }
}

/// When a limit ends that was hit at `hit`: "resets 3:45pm", "resets Oct 3, 3pm (UTC)", "will reset at 3pm". None if it does not say so clearly.
fn resets_at(error: &str, hit: Time) -> Option<Time> {
    let error = error.to_ascii_lowercase();
    let (_, after) = error.split_once("reset")?;
    // Claude Code writes the time of its computer.
    let ahead = |at| if after.contains("(utc)") { 0 } else { time::local_offset(at) };
    let hit_there = hit + ahead(hit);
    let (mut month, mut day) = (None, None);
    for word in after.split([' ', ',']).filter(|w| !matches!(*w, "" | "s" | "at" | "on")) {
        let half = word.get(..word.len().saturating_sub(2)).filter(|_| word.ends_with("am") || word.ends_with("pm"));
        if let Some(clock) = half {
            let (hour, minute) = clock.split_once(':').unwrap_or((clock, "0"));
            let (hour, minute): (i64, i64) = (hour.parse().ok().filter(|h| (1..=12).contains(h))?, minute.parse().ok().filter(|m| (0..60).contains(m))?);
            let of_day = (hour % 12 + if word.ends_with("pm") { 12 } else { 0 }) * HOUR + minute * MINUTE;
            let midnight = match (month, day) {
                (None, None) => hit_there - hit_there.rem_euclid(DAY) + if hit_there.rem_euclid(DAY) > of_day { DAY } else { 0 },
                (Some(month), Some(day)) => {
                    let year = time::utc(hit_there).year;
                    [year, year + 1].into_iter().filter_map(|year| time::from_parts(year, month, day, 0, 0, 0, 0)).find(|at| at + DAY > hit_there)?
                }
                _ => return None,
            };
            let there = midnight + of_day;
            return Some(there - ahead(there - ahead(there)));
        } else if month.is_none() {
            month = Some(time::MONTHS.iter().position(|m| m.get(..3).is_some_and(|m| m.eq_ignore_ascii_case(word)))? as u32 + 1);
        } else if day.is_none() {
            day = Some(word.parse().ok()?);
        } else {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_ends_when_it_says_so() {
        let hit = time::parse("2026-12-31T22:30:00Z").unwrap();
        for (error, at) in [
            ("You've hit your session limit \u{b7} resets 11:45pm (UTC)", Some("2026-12-31T23:45:00Z")),
            ("You've hit your session limit \u{b7} resets 12am (UTC)", Some("2027-01-01T00:00:00Z")),
            ("Claude usage limit reached. Your limit will reset at 3pm (UTC).", Some("2027-01-01T15:00:00Z")),
            ("You've hit your weekly limit \u{b7} resets Jan 3, 3:30pm (UTC)", Some("2027-01-03T15:30:00Z")),
            ("You've hit your weekly limit \u{b7} resets Dec 31 at 11pm (UTC)", Some("2026-12-31T23:00:00Z")),
            ("rate limit", None),
            ("Limit reached, resets in 5 hours", None),
            ("Limit reached, resets Jan 3 (UTC)", None),
            ("Limit reached, resets Jan 99, 3pm (UTC)", None),
            ("Limit reached, resets 13pm", None),
            ("Limit reached, resets Monday 3pm", None),
            ("Limit reached, resets \u{e9}pm", None),
            ("reset", None),
        ] {
            assert_eq!(at.and_then(time::parse), resets_at(error, hit), "{error}");
        }
        let local = resets_at("session limit \u{b7} resets 3:45pm", hit).map(time::local).unwrap();
        assert_eq!((15, 45), (local.hour, local.minute), "the clock of this computer");
    }
}
