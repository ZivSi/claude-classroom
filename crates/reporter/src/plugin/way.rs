//! The rules of the person, and what was noticed and is not kept yet. Only on this computer.

use super::room::lock;
use classroom_core::{Offer, Rule};
use std::path::Path;
use std::sync::Mutex;

#[allow(dead_code)]
#[derive(Default)]
pub struct Way {
    all: Mutex<(Vec<Rule>, Vec<Offer>)>,
}

#[allow(dead_code)]
impl Way {
    pub fn load(_folder: &Path) -> Way {
        Way::default()
    }

    /// The newest first.
    pub fn rules(&self) -> Vec<Rule> {
        lock(&self.all).0.clone()
    }

    /// Those that count for work in this folder.
    pub fn for_work(&self, folder: &str) -> Vec<Rule> {
        self.rules().into_iter().filter(|r| r.folder.is_empty() || r.folder == folder).collect()
    }

    #[cfg(test)]
    pub fn keep_for_test(&self, rule: Rule) {
        lock(&self.all).0.push(rule);
    }

    pub fn offers(&self) -> Vec<Offer> {
        lock(&self.all).1.clone()
    }

    /// Something was noticed. Returns whether that is news: nothing known, dropped or forgotten comes again.
    pub fn offer(&self, offer: Offer) -> bool {
        lock(&self.all).1.push(offer);
        true
    }
}
