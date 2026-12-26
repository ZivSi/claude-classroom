//! Who plays whom.

use crate::figure::{Figure, FigureTheme};
use classroom_core::Session;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A figure is kept, so that a session keeps its look and nothing is made twice.
pub struct Cast {
    pub theme: FigureTheme,
    /// By session. The first name is empty for the session itself, else it is the id of a subagent.
    figures: HashMap<String, Vec<(String, Rc<Figure>)>>,
}

impl Cast {
    pub fn new(theme: FigureTheme) -> Cast {
        Cast { theme, figures: HashMap::new() }
    }

    pub fn figure(&mut self, session: &Session, agent: &str) -> Rc<Figure> {
        let team = self.figures.entry(session.key().to_owned()).or_default();
        if let Some((_, figure)) = team.iter().find(|f| f.0 == agent) {
            return figure.clone();
        }
        // Only what never changes: a session keeps its character to the end, whatever happens to the app or the computer's name.
        let mut name = session.key().to_owned();
        if !agent.is_empty() {
            name = name + "\n" + agent;
        }
        let mut figure = Figure::create(self.theme, &name);
        // Pointers and keyboards show whose they are by their colour, so a team should not wear the same.
        for i in 0..20 {
            if agent.is_empty() || team.iter().all(|f| f.1.color() != figure.color()) {
                break;
            }
            figure = Figure::create(self.theme, &format!("{name}\n{i}"));
        }
        let figure = Rc::new(figure);
        team.push((agent.to_owned(), figure.clone()));
        figure
    }

    /// Forgets those who are not here any more.
    pub fn keep(&mut self, here: &[&Arc<Session>]) {
        let sessions: HashMap<&str, &Session> = here.iter().map(|s| (s.key(), &***s)).collect();
        self.figures.retain(|key, team| {
            let Some(session) = sessions.get(key.as_str()) else { return false };
            team.retain(|(agent, _)| agent.is_empty() || session.agents.iter().any(|a| !a.done && a.id == *agent));
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_has_the_same_character_for_ever() {
        let session = |id: usize, machine: &str| Session { machine: machine.into(), session_id: format!("session-{id}"), ..Session::default() };
        for theme in FigureTheme::ALL {
            let mut first = Cast::new(theme);
            let looks: Vec<_> = (0..50).map(|i| first.figure(&session(i, "MacBook"), "")).collect();
            // After a restart, in another order, beside others, and on a computer that has a new name
            let mut later = Cast::new(theme);
            later.figure(&session(99, "PC"), "");
            for i in (0..50).rev() {
                assert!(looks[i].looks_like(&later.figure(&session(i, "macbook.home"), "")));
            }
        }
    }
}
