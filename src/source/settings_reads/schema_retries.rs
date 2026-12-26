//! When the description of a module's settings, which its page is built from,
//! is asked for again after it couldn't be read. Without one the page has
//! nothing to show, and nothing else would ask before a setting changes.
//! CortexKit's service can lack it for as long as the module isn't running, so
//! a module that starts is asked again at once.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use alfonso_core::wire::retry_wait;

#[derive(Default)]
pub(super) struct Retries {
    /// The modules asked for a description that hasn't been read yet.
    asked: HashMap<String, Asked>,
    /// The modules some window showed at the last poll.
    in_sight: BTreeSet<String>,
}

#[derive(Default)]
struct Asked {
    /// Whether the module ran when it was asked, or at the last poll since.
    /// Unset where neither is known.
    ran: Option<bool>,
    /// How often in a row the description couldn't be read.
    failures: u32,
    /// When it is asked for again. Unset until a poll finds its page in sight.
    again: Option<Instant>,
}

impl Retries {
    /// The description of `module` is asked for now, while the module `runs`
    /// or not.
    pub(super) fn asked(&mut self, module: &str, runs: bool) {
        self.asked.entry(module.to_owned()).or_default().ran = Some(runs);
    }

    /// The description of `module` was answered, `read` or not.
    pub(super) fn answered(&mut self, module: &str, read: bool) {
        if read {
            self.asked.remove(module);
            return;
        }
        let asked = self.asked.entry(module.to_owned()).or_default();
        asked.failures = asked.failures.saturating_add(1);
        asked.again = None;
    }

    /// Everything is asked for again over the new connection, so the pauses
    /// start over.
    pub(super) fn link_changed(&mut self) {
        self.asked.clear();
    }

    /// The modules to ask again now, of those in `shown` that `lacks` a
    /// description says have none and no read under way, and how long the
    /// next one still waits. `runs` says whether a module runs.
    pub(super) fn poll(
        &mut self,
        shown: &BTreeSet<&String>,
        lacks: impl Fn(&String) -> bool,
        runs: impl Fn(&String) -> bool,
        now: Instant,
    ) -> (Vec<String>, Option<Duration>) {
        let mut due = Vec::new();
        let mut wait: Option<Duration> = None;
        for &module in shown.iter().filter(|module| lacks(module)) {
            let asked = self.asked.entry(module.clone()).or_default();
            let runs = runs(module);
            let started = asked.ran.replace(runs) == Some(false) && runs;
            let arrives = !self.in_sight.contains(module);
            let again = *asked
                .again
                .get_or_insert_with(|| now + retry_wait(asked.failures));
            if started || arrives || again <= now {
                asked.again = None;
                due.push(module.clone());
            } else {
                let left = again - now;
                wait = Some(wait.map_or(left, |wait| wait.min(left)));
            }
        }
        self.in_sight = shown.iter().map(|module| (*module).clone()).collect();
        (due, wait)
    }
}
