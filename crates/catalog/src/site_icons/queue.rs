//! How many icon downloads run at once: at most [`AT_ONCE`](super::AT_ONCE)
//! across every website, and one per website. A website asked for again
//! while its download waits or runs is not asked twice.

use std::collections::{BTreeSet, VecDeque};

#[derive(Debug, Default)]
pub struct Queue {
    waiting: VecDeque<String>,
    running: BTreeSet<String>,
}

impl Queue {
    /// Adds `host` to the waiting downloads. False when it already waits or
    /// runs.
    pub fn ask(&mut self, host: &str) -> bool {
        if self.running.contains(host) || self.waiting.iter().any(|each| each == host) {
            return false;
        }
        self.waiting.push_back(host.to_owned());
        true
    }

    /// The next download to start, in the order they were asked for, while
    /// fewer than [`AT_ONCE`](super::AT_ONCE) run.
    pub fn start_next(&mut self) -> Option<String> {
        if self.running.len() >= super::AT_ONCE {
            return None;
        }
        let host = self.waiting.pop_front()?;
        self.running.insert(host.clone());
        Some(host)
    }

    /// `host`'s download ended, however it ended.
    pub fn done(&mut self, host: &str) {
        self.running.remove(host);
    }

    pub fn running(&self) -> usize {
        self.running.len()
    }

    pub fn is_idle(&self) -> bool {
        self.running.is_empty() && self.waiting.is_empty()
    }
}
