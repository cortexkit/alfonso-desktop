//! Accepting a replacement is a separate choice from approving a folder.

use super::{Action, App, Target, WindowId, actions, paired, rules};
use alfonso_core::wire::projects::{Pending, RootIdentity, Write};
use rune::Tx;

pub(super) const USE_FOLDER: &str = "Use this folder";
pub(super) const QUESTION: &str = "Is the folder at this path the same project as before? It keeps the project’s memories. Fonsos can work in it once you approve it.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Folder {
    project: String,
    pub(super) path: String,
    epoch: String,
}

impl Folder {
    pub(super) fn replaced(project: &str, folder: &rules::Folder<'_>) -> Option<Self> {
        let record = folder.record?;
        (record.identity == Some(RootIdentity::Replaced)).then_some(())?;
        let epoch = record
            .registration_epoch
            .as_deref()
            .filter(|epoch| !epoch.is_empty())?;
        Some(Self {
            project: project.into(),
            path: folder.path.into(),
            epoch: epoch.into(),
        })
    }

    fn current(&self, s: &App, window: WindowId, pane: u64) -> bool {
        if !paired::shown_uncovered(s, window, pane)
            || s.windows.get(window).menu.is_some()
            || actions::detail_project(s, window).as_ref() != Some(&(pane, self.project.clone()))
            || s.data.projects.failed
            || s.data.projects.list_pending.is_some()
        {
            return false;
        }
        let Some(list) = s.data.projects.registry.as_ref() else {
            return false;
        };
        let mut folders = list
            .projects
            .iter()
            .flatten()
            .flat_map(|project| {
                rules::folders(project)
                    .into_iter()
                    .map(move |folder| (project.id(), folder))
            })
            .filter(|(_, folder)| folder.path == self.path);
        // The daemon takes only a path; don't use it for an ambiguous registration.
        let (Some((Some(project), folder)), None) = (folders.next(), folders.next()) else {
            return false;
        };
        Self::replaced(project, &folder).as_ref() == Some(self)
    }
}

pub(super) struct Review {
    pub(super) window: WindowId,
    pub(super) pane: u64,
    folder: Folder,
    number: u64,
}

pub(super) fn can_approve(s: &App, path: &str, pane: u64, tx: &Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some((shown, project)) = actions::detail_project(s, window) else {
        return false;
    };
    shown == pane
        && s.data
            .projects
            .registry
            .as_ref()
            .and_then(|list| list.project(&project))
            .is_some_and(|project| {
                rules::folders(project)
                    .iter()
                    .any(|folder| folder.path == path && folder.can_approve())
            })
}

fn review(s: &App, window: WindowId, pane: u64) -> Option<&Review> {
    s.panes
        .projects
        .rebind_review
        .as_ref()
        .filter(|review| review.window == window && review.pane == pane)
}

pub(super) fn on_row(s: &App, window: WindowId, pane: u64, folder: &Folder) -> Option<u64> {
    let review = review(s, window, pane)?;
    (&review.folder == folder).then_some(review.number)
}

pub(super) fn open(s: &mut App, pane: u64, folder: Folder, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.panes.projects.prompted_write_pending()
        || s.panes.projects.sending.is_some()
        || !folder.current(s, window, pane)
    {
        return;
    }
    let state = &mut *s.panes.projects;
    state.serial += 1;
    state.rebind_review = Some(Review {
        window,
        pane,
        folder,
        number: state.serial,
    });
    crate::ui::focus_when_shown(tx, Action::RebindCancel.id());
}

pub(super) fn cancel(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = review(s, window, pane) else {
        return false;
    };
    let key = Action::Rebind(review.folder.clone()).id();
    s.panes.projects.rebind_review = None;
    crate::ui::focus_when_shown(tx, key);
    true
}

pub(super) fn confirm(s: &mut App, pane: u64, number: u64, tx: &Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = review(s, window, pane).filter(|review| review.number == number) else {
        return;
    };
    let folder = &review.folder;
    if s.panes.projects.prompted_write_pending() || !folder.current(s, window, pane) {
        return;
    }
    let write = Write::rebind(&folder.project, &folder.path);
    let target = Target::Rebind(folder.path.clone());
    if actions::send(s, target, Pending::one(write), tx) {
        s.panes.projects.rebind_review = None;
    }
}
