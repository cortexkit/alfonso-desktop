use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::panes::rail::RailList;
use crate::panes::settings::navigation::Tab;
use crate::panes::settings::{Page, saved_page};
use crate::views::{Pages, WindowChoices, saved_rail};
use crate::wire::fleet::Fleet;

use super::{
    Display, MIN_SIZE, Opening, Saved, SavedBounds, read_snapshot, resolve, write_snapshot,
};

/// A window's content size in points and whether it was maximized, independent
/// of the output the Wayland compositor puts it on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaylandSize {
    width: f32,
    height: f32,
    pub maximized: bool,
}

impl WaylandSize {
    pub fn new((width, height): (f32, f32), maximized: bool) -> Option<Self> {
        // Even when the compositor reports no outputs, a corrupt file must
        // not be able to request an arbitrarily large rendering surface.
        const MAX_POINTS: f32 = 16_384.;
        ((MIN_SIZE.0..=MAX_POINTS).contains(&width) && (MIN_SIZE.1..=MAX_POINTS).contains(&height))
            .then_some(Self {
                width,
                height,
                maximized,
            })
    }

    pub fn points(self) -> (f32, f32) {
        (self.width, self.height)
    }
}

fn wayland_size<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<WaylandSize>, D::Error> {
    // Read the JSON member separately so even a number too large for serde's
    // floating-point decoder cannot discard the rest of the window record.
    let raw = Box::<serde_json::value::RawValue>::deserialize(input)?;
    Ok(serde_json::from_str::<WaylandSize>(raw.get())
        .ok()
        .and_then(|size| WaylandSize::new(size.points(), size.maximized)))
}

/// Everything that reopens in one window, apart from its runtime id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowRecord {
    /// Id of the page or place it shows. Older files store this under `view`.
    #[serde(alias = "view")]
    pub page: String,
    /// Where it opens, if the system reports a place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Saved>,
    /// What size to ask for on Wayland, where the compositor chooses the place.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "wayland_size"
    )]
    pub wayland_size: Option<WaylandSize>,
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
    /// Where the keyboard was. Kept only by a copy that closed to be opened
    /// again at once, and taken off the record by the copy that follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<KeyboardLeft>,
    /// The Settings page the window showed when it showed the Settings place,
    /// by its stable name in the file ([`saved_page`]). Absent on an older
    /// record, on another place, or when the file's name isn't known to this
    /// build; then Settings opens on its default page as before.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "saved_page::serialize_page",
        deserialize_with = "saved_page::deserialize_page"
    )]
    pub settings_page: Option<Page>,
    /// The tab of AI Model Routing's own page, when `settings_page` is that
    /// page. Absent opens the tab the page opens on itself.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "saved_page::serialize_tab",
        deserialize_with = "saved_page::deserialize_tab"
    )]
    pub settings_tab: Option<Tab>,
}

/// How the keyboard stood in a window as Alfonso closed to be opened again:
/// the person may go on typing without seeing that the window is a new one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardLeft {
    /// The window was the one the person was in.
    pub active: bool,
    /// The text field in it that had the keyboard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<FieldLeft>,
}

/// A text field by the name the window draws it under, which is the same
/// after a restart as long as the window shows the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldLeft {
    pub key: String,
    /// The ends of the selection in bytes of its words, equal for a caret.
    /// None in a field whose words Alfonso doesn't keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<(usize, usize)>,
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
        // Only the Settings place holds a Settings page. Spending is a link to
        // Budgets in Analytics rather than a page a Settings pane holds, and
        // a routing tab belongs only to AI Model Routing's own page.
        if self.page != crate::views::SETTINGS_PLACE || self.settings_page == Some(Page::Spending) {
            self.settings_page = None;
        }
        if !self
            .settings_page
            .as_ref()
            .is_some_and(saved_page::keeps_tab)
        {
            self.settings_tab = None;
        }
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
