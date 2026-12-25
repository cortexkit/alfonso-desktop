use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::panes::rail::RailList;
use crate::views::{Pages, WindowChoices, saved_rail};
use crate::wire::fleet::Fleet;

use super::{Display, Opening, Saved, SavedBounds, read_snapshot, resolve, write_snapshot};

/// Everything that reopens in one window, apart from its runtime id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowRecord {
    /// Id of the page or place it shows. Older files store this under `view`.
    #[serde(alias = "view")]
    pub page: String,
    /// Where it opens, if the system reports a place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Saved>,
    /// Picks and tab overrides for live pages, keyed by page and node id.
    #[serde(default, skip_serializing_if = "WindowChoices::is_empty")]
    pub choices: WindowChoices,
    /// The focused agent, or an empty string when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// The rail's width choice. Absent takes the views file's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_open: Option<bool>,
    /// The workspace an earlier build's rail showed: explicit null for
    /// every workspace. Read only in a record without `rail_list`, and never
    /// written; [`Self::restore`] turns it into [`Self::rail_list`].
    #[serde(default, skip_serializing, deserialize_with = "present_scope")]
    pub scope: Option<Option<String>>,
    /// The rail's list ([`crate::views::saved_rail`]). Absent, with no
    /// `scope` either, takes the views file's list. An earlier build reads
    /// a record without `scope` that way too.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::views::saved_rail"
    )]
    pub rail_list: Option<RailList>,
    /// The place rows the window's rail line was left at. Windows of
    /// different heights want the line in different places, so each record
    /// keeps its own. Absent takes the views file's line; explicit null puts
    /// it where every place fits.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_rows"
    )]
    pub rail_place_rows: Option<Option<u32>>,
}

fn present_scope<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(input).map(Some)
}

fn present_rows<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Option<u32>>, D::Error> {
    Option::deserialize(input).map(Some)
}

impl WindowRecord {
    /// Uses the loaded views and the whole identity fleet to validate a record.
    /// Before the first identity list, a saved pick is kept even if its agent is not known yet.
    pub fn restore(mut self, pages: &Pages, fleet: &Fleet) -> Self {
        if pages.get(&self.page).is_none() {
            self.page = pages
                .views()
                .first()
                .map_or_else(String::new, |p| p.id.clone());
        }
        self.choices.retain_live_nodes(pages);
        self.choices.retain_listed_picks(fleet);
        self.focus
            .get_or_insert_with(|| pages.focus.clone().unwrap_or_default());
        self.rail_open.get_or_insert(pages.rail_open);
        // A list saved under `rail_list` wins over an earlier build's
        // `scope`, which stands for its list at once, before the fleet has
        // said which workspaces there are.
        let legacy = self.scope.take();
        self.rail_list.get_or_insert_with(|| match legacy {
            Some(scope) => saved_rail::legacy(scope.as_deref()),
            None => pages.rail_list(),
        });
        self.rail_place_rows.get_or_insert(pages.rail_place_rows);
        self
    }

    /// Where to open this record on the available displays.
    pub fn opening(&self, displays: &[Display], primary: Option<SavedBounds>) -> Opening {
        let (display, bounds, maximized) = resolve(self.place.as_ref(), displays, primary);
        Opening {
            display,
            bounds,
            maximized,
            view: Some(self.page.clone()),
        }
    }
}

/// Complete window-file snapshot in registration order. Replaces `SavedWindows`
/// once callers save and restore each window's own selections.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowRecords {
    pub windows: Vec<WindowRecord>,
}

impl WindowRecords {
    /// Reads every window, accepting old records that saved only place and page.
    pub fn read(dir: Option<&Path>, report: impl FnOnce(&str)) -> Self {
        read_snapshot(dir, report)
    }

    /// Publishes one complete snapshot without overwriting the old one in place.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        write_snapshot(dir, |out| Ok(serde_json::to_writer_pretty(out, self)?))
    }
}

/// Every live window in registration order, independent of the order in which
/// native windows open or gain focus. Replaces `Windows` when each window has
/// its own record.
#[derive(Default)]
pub struct WindowRegistry {
    open: Vec<(u64, WindowRecord)>,
    focused: Vec<u64>,
    last_closed: Option<WindowRecord>,
}

impl WindowRegistry {
    /// Appends a window once. Register restored windows in record order.
    pub fn register(&mut self, id: u64, record: WindowRecord) -> bool {
        if self.record(id).is_some() {
            return false;
        }
        self.last_closed = None;
        self.open.push((id, record));
        true
    }

    /// The number of live windows.
    pub fn count(&self) -> usize {
        self.open.len()
    }

    /// The first registered window that is still live.
    pub fn first(&self) -> Option<u64> {
        self.open.first().map(|(id, _)| *id)
    }

    /// Reports which live window just gained keyboard focus.
    pub fn focused(&mut self, id: u64) {
        if self.record(id).is_some() {
            self.focused.retain(|key| *key != id);
            self.focused.push(id);
        }
    }

    /// The most recently focused live window, if any has gained focus.
    pub fn last_used(&self) -> Option<u64> {
        self.focused.last().copied()
    }

    /// The record currently held for one window, including its last known place.
    pub fn record(&self, id: u64) -> Option<&WindowRecord> {
        self.open
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, record)| record)
    }

    /// Replaces one window's record and reports whether it changed.
    pub fn update(&mut self, id: u64, record: WindowRecord) -> bool {
        let Some((_, held)) = self.open.iter_mut().find(|(key, _)| *key == id) else {
            return false;
        };
        if *held == record {
            return false;
        }
        *held = record;
        true
    }

    /// Removes a window from the live set. The last one's record still reopens.
    pub fn close(&mut self, id: u64) {
        let Some(index) = self.open.iter().position(|(key, _)| *key == id) else {
            return;
        };
        let (_, record) = self.open.remove(index);
        self.focused.retain(|key| *key != id);
        if self.open.is_empty() {
            self.last_closed = Some(record);
        }
    }

    /// Takes every record in registration order, without the runtime ids.
    pub fn saved(&self) -> WindowRecords {
        WindowRecords {
            windows: self
                .open
                .iter()
                .map(|(_, record)| record)
                .chain(&self.last_closed)
                .cloned()
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests;
