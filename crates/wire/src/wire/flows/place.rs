//! Flows place choices and independent lifecycles for on-demand data.

use super::{Flow, Overview};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Flows,
    Templates,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StateFilter {
    #[default]
    All,
    Running,
    Paused,
    Failed,
}

/// One group of the Flows list, named by the package its flows are made
/// from: a template's name, or the package a persona installs. Every copy of
/// one package is one group, whichever persona gave or allowed it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GroupKey(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersonaWrite {
    Sending,
    Rereading,
    Refused,
}

/// A separate ledger because an older basal's page of removed flows also
/// contains the installed ones, which may be older than what the installed
/// overview watch holds.
#[derive(Default)]
pub struct RemovedPages {
    pub rows: Vec<Flow>,
    pub cursor: Option<String>,
    pub error: Option<String>,
    loaded: bool,
    pending: Option<Page>,
    issued: std::collections::HashSet<String>,
    seen: std::collections::HashSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    First,
    More(String),
}

impl Page {
    pub fn cursor(&self) -> Option<&str> {
        match self {
            Self::First => None,
            Self::More(cursor) => Some(cursor),
        }
    }
}

impl RemovedPages {
    pub fn begin(&mut self, near_end: bool) -> Option<Page> {
        if self.pending.is_some() || self.error.is_some() {
            return None;
        }
        let next = if !self.loaded {
            Page::First
        } else if near_end {
            Page::More(self.cursor.clone()?)
        } else {
            return None;
        };
        self.pending = Some(next.clone());
        Some(next)
    }

    pub fn apply(&mut self, page: Page, result: Result<(Overview, Vec<String>), String>) {
        if self.pending.as_ref() != Some(&page) {
            return;
        }
        self.pending = None;
        let (overview, unreadable) = match result {
            Ok(answer) => answer,
            Err(error) => {
                crate::log_line!("flows: removed page: {error}");
                self.error = Some(error);
                return;
            }
        };
        for line in unreadable {
            crate::log_line!("flows: skipped {line}");
        }
        self.loaded = true;
        if let Page::More(cursor) = page {
            self.issued.insert(cursor);
        }
        self.cursor = overview.removed_next_cursor.filter(|cursor| {
            if self.issued.contains(cursor) {
                crate::log_line!("flows: removed page repeated a cursor");
                false
            } else {
                true
            }
        });
        self.rows.extend(
            overview
                .flows
                .into_iter()
                .filter(|flow| flow.state == "removed" && self.seen.insert(flow.id.clone())),
        );
    }

    /// The page on its way was asked over a link that is gone, so it is
    /// asked for again.
    pub(super) fn interrupted(&mut self) {
        self.pending = None;
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }
}
