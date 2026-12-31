//! Whether a session makes a plan right now. The page then shows it with a paper notebook and a pencil.

use crate::{Session, SessionStatus, Time};

/// "Plan the emails", but not "Planet map" or "Follow the plan".
fn is_plan_step(words: &str) -> bool {
    let first = words.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or_default();
    ["plan", "planning"].iter().any(|w| first.eq_ignore_ascii_case(w))
}

impl Session {
    /// It works in plan mode, or at a step of its own list that is a plan. Whoever runs tests is in the laboratory instead.
    pub fn is_planning(&self, now: Time) -> bool {
        (self.plan_mode || self.plan.present().is_some_and(is_plan_step)) && !self.waits && self.status_at(now) == SessionStatus::Working && !self.is_testing(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionReport;

    #[test]
    fn knows_a_step_that_plans() {
        assert!(["Plan the emails", "planning", "Plan: login"].iter().all(|w| is_plan_step(w)));
        assert!(!["Planet map", "Follow the plan", "", "Write plan.md"].iter().any(|w| is_plan_step(w)));
    }

    #[test]
    fn plans_in_plan_mode_and_only_while_it_works() {
        let mut session = Session::default();
        let mut tell = |status, plan_mode, agent: &str, action: &str| {
            let report = SessionReport { status: Some(status), plan_mode, action: Some(action.into()), agent: Some(agent.into()), ..SessionReport::default() };
            session.update(&report, 1000, 1000);
            session.is_planning(1000)
        };
        use SessionStatus::*;
        assert!(!tell(Working, None, "", "grep"));
        assert!(tell(Working, Some(true), "", "grep"));
        assert!(tell(Working, None, "", "read a.rs"), "an older report does not say it");
        assert!(tell(Working, Some(false), "a1", "read b.rs"), "an agent has a mode of its own");
        assert!(!tell(Working, Some(true), "", "npm test"), "it is in the laboratory");
        assert!(!tell(NeedsYou, Some(true), "", "plan"), "it shows its plan");
        assert!(!tell(Working, Some(false), "", "edit a.rs"), "the plan is approved");
    }
}
