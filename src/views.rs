//! Saves and loads pages, and adapts shared view trees for drawing.

use std::path::{Path, PathBuf};

use alfonso_core::views::{self, Pages, SavedViews};
pub use alfonso_core::views::{Axis, Child, Component, Extent, Node, Reach, SavedView as View};

/// Where the window keeps its pages.
#[derive(Default)]
pub struct ViewsFile {
    file: Option<PathBuf>,
    /// Writes the file; the app's own, which its quit waits for.
    pub(crate) saves: crate::snapshot_writer::Saves,
    // The places' height an earlier app saved, in points, written back as it
    // was read. The line is now kept as rows, with the rail's other state.
    pub rail_places: Option<u32>,
}

impl ViewsFile {
    /// Opens the pages file. A script-driven window can read it but leaves it untouched.
    pub fn open(config: Option<&Path>, looks_only: bool) -> (Self, Option<Pages>) {
        let Some(config) = config else {
            return (Self::default(), None);
        };
        let file = config.join("views.json");
        let (saved, migrated) = match read(&file) {
            Ok(read) => read,
            Err(ReadError::Missing) => (None, None),
            Err(ReadError::Unreadable(reason)) => {
                if !looks_only {
                    let aside = file.with_extension("unreadable.json");
                    match std::fs::rename(&file, &aside) {
                        Ok(()) => alfonso_core::log_line!(
                            "{} could not be read ({reason}); kept as {}",
                            file.display(),
                            aside.display()
                        ),
                        Err(error) => {
                            alfonso_core::log_line!(
                                "{} could not be read ({reason}) or moved aside ({error})",
                                file.display()
                            );
                            return (Self::default(), None);
                        }
                    }
                }
                (None, None)
            }
        };
        let rail_places = saved.as_ref().and_then(|saved| saved.rail_places);
        let store = Self {
            file: Some(file),
            saves: Default::default(),
            rail_places,
        };
        if let Some(migrated) = migrated {
            store.save(&migrated, looks_only);
        }
        (store, saved)
    }

    /// Writes pages only for a real window with a settings folder.
    pub fn save(&self, state: &Pages, looks_only: bool) {
        if looks_only {
            return;
        }
        let Some(file) = &self.file else {
            return;
        };
        let text = state.to_text().expect("views serialize");
        self.saves.save(file, text.into());
    }
}

enum ReadError {
    Missing,
    Unreadable(String),
}

/// Reads the pages. When they hold an earlier build's chats or titles, or a
/// pane of a component this build has retired, the second value is the pages
/// as this build opens them, to write back.
fn read(file: &Path) -> Result<(Option<Pages>, Option<Pages>), ReadError> {
    let text = std::fs::read_to_string(file).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ReadError::Missing
        } else {
            ReadError::Unreadable(error.to_string())
        }
    })?;
    let unreadable = |error: serde_json::Error| ReadError::Unreadable(error.to_string());
    let (pages, retired) = Pages::read_text(&text).map_err(unreadable)?;
    let chats = SavedViews::from_text(&text)
        .map_err(unreadable)?
        .migrate_chats();
    let migrated = (chats || retired)
        .then(|| Pages::from_text(&text).map(|again| Pages::initial(Some(again))))
        .transpose()
        .map_err(unreadable)?;
    Ok((Some(pages), migrated))
}

/// Visits shared layout data in the form Rune's drawing code uses.
pub(crate) trait NodeView {
    /// Borrows each group's Alfonso for this frame.
    fn group_subjects(&self) -> Vec<(u64, &str)>;
    /// Borrows the group and Alfonso a pane follows.
    fn pane_subject(&self, pane: u64) -> Option<(u64, &str)>;
    /// The split drawn at the holder's path, for a resize.
    fn split_mut(&mut self, path: &str) -> Option<&mut Vec<Child>>;
    /// The split drawn at the holder's path: its axis and children.
    fn split_at(&self, path: &str) -> Option<(Axis, &[Child])>;
    /// The shown component and the tabs the holder draws beside it.
    fn pane_tabs(&self, pane: u64) -> Option<(Component, &[Component])>;
}

impl NodeView for Node {
    fn group_subjects(&self) -> Vec<(u64, &str)> {
        match self {
            Node::Pane { .. } => Vec::new(),
            Node::Group { id, agent, .. } => vec![(*id, agent)],
            Node::Split { children, .. } => children
                .iter()
                .flat_map(|child| child.node.group_subjects())
                .collect(),
        }
    }

    fn pane_subject(&self, pane: u64) -> Option<(u64, &str)> {
        let group = self.group_of(pane)?;
        let Node::Group { agent, .. } = self.find(group)? else {
            return None;
        };
        Some((group, agent))
    }
    fn split_mut(&mut self, path: &str) -> Option<&mut Vec<Child>> {
        let mut node = self;
        for step in path.split('.').skip(1) {
            node = match node {
                Node::Split { children, .. } => {
                    &mut children.get_mut(step.parse::<usize>().ok()?)?.node
                }
                Node::Group { root, .. } if step == "g" => root,
                _ => return None,
            };
        }
        match node {
            Node::Split { children, .. } => Some(children),
            _ => None,
        }
    }

    fn split_at(&self, path: &str) -> Option<(Axis, &[Child])> {
        let mut node = self;
        for step in path.split('.').skip(1) {
            node = match node {
                Node::Split { children, .. } => &children.get(step.parse::<usize>().ok()?)?.node,
                Node::Group { root, .. } if step == "g" => root,
                _ => return None,
            };
        }
        match node {
            Node::Split { axis, children } => Some((*axis, children)),
            _ => None,
        }
    }

    fn pane_tabs(&self, pane: u64) -> Option<(Component, &[Component])> {
        let Node::Pane {
            component, tabs, ..
        } = self.find(pane)?
        else {
            return None;
        };
        Some((*component, tabs))
    }
}

/// The length each child of a split `length` long is drawn at, none below
/// its least length in `least`. Rune's split always lays out all of its
/// children.
pub fn fitted(children: &[Child], least: &[f32], length: f32) -> Vec<f32> {
    views::fitted(children, &vec![true; children.len()], least, length)
}
pub use alfonso_core::views::drag_gap;

/// Titles a button or card uses to open a place.
pub const NEEDS_PLACE: &str = alfonso_core::panes::needs::TITLE;
pub const SETTINGS_PLACE: &str = alfonso_core::views::SETTINGS_PLACE;
pub const COMPUTERS_PLACE: &str = "Computers";

/// The saved identity stays the same for window placement and history: the
/// Asks place still opens the view saved as its earlier name.
pub fn place_key(name: &str) -> &str {
    match name {
        NEEDS_PLACE => alfonso_core::panes::needs::SAVED_PLACE_ID,
        other => other,
    }
}
