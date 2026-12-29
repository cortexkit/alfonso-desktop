//! The local record of the newest entry displayed in each ask's thread, by
//! which a reply that arrived since is marked new.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
};

const FILE: &str = "ask-replies-seen.json";

/// For each ask, the time of the newest thread entry this app has shown.
#[derive(Default)]
pub(in crate::panes) struct SeenReplies {
    file: Option<PathBuf>,
    held: HashMap<String, i64>,
    /// A draw reports the thread it showed; the next poll keeps the mark.
    shown: RefCell<Vec<(String, i64)>>,
}

impl SeenReplies {
    pub(super) fn load(dir: Option<&Path>) -> Self {
        let file = dir.map(|dir| dir.join(FILE));
        let held = file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file,
            held,
            shown: RefCell::default(),
        }
    }

    /// The time of the newest entry of `ask`'s thread shown so far.
    pub(in crate::panes) fn get(&self, ask: &str) -> Option<i64> {
        self.held.get(ask).copied()
    }

    /// Queues a mark only if it advances what is saved or already queued.
    pub(in crate::panes) fn drew(&self, ask: &str, at: i64) -> bool {
        let mut shown = self.shown.borrow_mut();
        if self.get(ask).is_some_and(|seen| seen >= at)
            || shown.iter().any(|(id, seen)| id == ask && *seen >= at)
        {
            return false;
        }
        shown.push((ask.to_string(), at));
        true
    }

    /// Whether a draw queued a mark since the last `record`.
    pub(in crate::panes) fn has_marks(&self) -> bool {
        !self.shown.borrow().is_empty()
    }

    /// Keeps the marks queued by draws since the last call, in memory and in
    /// the file, and returns whether any were kept. A window a script
    /// drives (`looks_only`) keeps none: a picture of an ask must not mark
    /// its replies as read.
    pub(in crate::panes) fn record(
        &mut self,
        saves: &crate::snapshot_writer::Saves,
        looks_only: bool,
        closed: impl Fn(&str) -> bool,
    ) -> bool {
        let shown = std::mem::take(self.shown.get_mut());
        if looks_only || shown.is_empty() {
            return false;
        }
        for (ask, at) in shown {
            // A question can disappear from the list while its computer
            // reconnects. Only a closed question can lose its read mark.
            self.held.retain(|id, _| id == &ask || !closed(id));
            self.held.insert(ask, at);
        }
        if let Some(file) = &self.file {
            let bytes = serde_json::to_vec_pretty(&self.held).expect("the times serialize");
            saves.save(file, bytes);
        }
        true
    }
}
