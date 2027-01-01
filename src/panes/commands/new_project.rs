//! The question the New menu's Project… asks when the window's rail list
//! doesn't settle which workspace a new project goes into
//! (`crate::panes::projects::add_project`). It is New Alfonso's workspace
//! step in the command list's box: the workspaces the registry lists, in
//! name order with their counts, searched by what is typed, and then
//! "New workspace…" for a project that needs a workspace made with it.
//! Picking a workspace opens the Projects place's Add project form for it.
//! Nothing is sent until that form's own Add press.

use alfonso_core::commands::{Lead, Section};
use alfonso_core::panes::new_alfonso::{
    self as steps,
    picker::{self, Abilities, List, Lists, Pick, Step, Workspace},
};
use rune::Tx;
use sentences::{Language, text};

use super::{Choice, Content, Opened, Pending, opened, opened_mut};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, WindowId};

/// What a screen reader calls the box.
pub(crate) const NAME: &str = "New project";
pub(crate) const PLACEHOLDER: &str = "Pick the workspace for the new project";
/// The row that reads the registry again after it couldn't be read, in the
/// words of the Projects form's own button.
pub(crate) const READ_AGAIN: &str = "Read again";

/// What a row of the box does when it is picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Picked {
    /// Add the project to the workspace with this id, if the registry
    /// still lists it when the row is picked.
    Workspace(String),
    /// "New workspace…": the form that makes a workspace with its first
    /// project.
    NewWorkspace,
    /// "Read again", after the registry couldn't be read.
    ReadAgain,
}

/// What the box offers, as the registry said when the window last looked.
pub(crate) struct Chooser {
    choices: List<Workspace>,
    /// What the search held when the workspace the keyboard was on left the
    /// registry, while the keyboard has been on no row since; none
    /// otherwise.
    lost: Option<String>,
}

impl Chooser {
    /// What the box says in place of rows while it has none to offer yet.
    pub(super) fn waiting(&self) -> Option<&'static str> {
        matches!(self.choices, List::Reading).then_some(steps::READING)
    }
}

/// What the box offers now. Only a registry whose last read answered with
/// its workspaces offers them. Before any answer, and while a read is on
/// its way after a failure, the box says it is reading. Once a read has
/// failed it offers to read the registry again, even with an older list
/// still held, as it does for an answer without the workspaces. Neither
/// is ever shown as a registry with no workspaces, nor as the older list.
fn choices(s: &App) -> List<Workspace> {
    let held = &s.data.projects;
    match held.registry.as_ref() {
        Some(list) if !held.failed && list.workspaces.is_some() => {
            picker::workspaces(Some(list), false, &s.data.fleet)
        }
        _ if held.list_pending.is_some() || (held.registry.is_none() && !held.failed) => {
            List::Reading
        }
        _ => List::Unread,
    }
}

/// The rows for `choices`, in one section: the box's search ranks them.
fn sections(choices: &List<Workspace>) -> Vec<Section<Choice>> {
    let row = |label: &str, lead, detail: String, picked| Choice {
        lead,
        label: label.to_owned(),
        detail: (!detail.is_empty()).then_some(detail),
        keys: Vec::new(),
        label_gives_way: true,
        action: Pending::NewProject(picked),
    };
    let rows: Vec<Choice> = match choices {
        List::Read(_) => picker::rows(
            &Lists {
                workspaces: choices.clone(),
                ..Lists::default()
            },
            Abilities::default(),
            &Step::Workspace,
            "",
            Language::English,
        )
        .into_iter()
        .flat_map(|section| section.rows)
        .filter_map(|space| {
            let Pick::Space(steps::Space::Listed { id, .. }) = space.pick else {
                return None;
            };
            Some(row(
                &text(&space.title),
                Lead::Workspace,
                space.detail.as_ref().map(text).unwrap_or_default(),
                Picked::Workspace(id),
            ))
        })
        .chain([row(
            steps::NEW_WORKSPACE,
            Lead::Blank,
            steps::FIRST_PROJECT.into(),
            Picked::NewWorkspace,
        )])
        .collect(),
        List::Unread => vec![row(
            READ_AGAIN,
            Lead::Blank,
            steps::UNREAD.into(),
            Picked::ReadAgain,
        )],
        List::Reading => Vec::new(),
    };
    if rows.is_empty() {
        Vec::new()
    } else {
        vec![Section::untitled(rows)]
    }
}

/// Opens the box over the window `which`, unless a dialog is open there.
/// Its search field takes the keyboard as the command list's does, and
/// Esc gives the keyboard back to where it was. The poll reads the
/// registry for it when it hasn't been read.
pub(crate) fn open(s: &mut App, which: WindowId) {
    if s.windows.get(which).dialog.is_some() {
        return;
    }
    let choices = choices(s);
    let sections = sections(&choices);
    let mut list = Opened::with_choices(NAME, PLACEHOLDER, sections.clone(), sections);
    list.chooser = Some(Chooser {
        choices,
        lost: None,
    });
    s.open_dialog(which, Dialog::Commands(Box::new(list)));
    s.wake_for_poll();
}

/// Whether `dialog` is the box, whose rows the registry gives.
pub(crate) fn asks(dialog: Option<&Dialog>) -> bool {
    matches!(dialog, Some(Dialog::Commands(list)) if list.chooser.is_some())
}

/// Whether picking `picked` closes the box, to act once it has gone. Read
/// again acts in place. A workspace is checked by its id against the
/// registry as held now, not by its row or its name: one gone since its row
/// was drawn opens nothing, and the rows catch up.
pub(super) fn closes(s: &mut App, picked: &Picked, tx: &Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    match picked {
        Picked::ReadAgain => {
            read_again(s);
            sync(s, which);
            false
        }
        Picked::Workspace(id) if crate::panes::projects::workspace_name(s, id).is_none() => {
            sync(s, which);
            false
        }
        Picked::Workspace(_) | Picked::NewWorkspace => true,
    }
}

/// What a picked row does once the box has closed.
pub(super) fn run(s: &mut App, picked: Picked, tx: &mut Tx) {
    match picked {
        Picked::Workspace(id) => crate::panes::projects::add_project_to(s, &id, tx),
        Picked::NewWorkspace => crate::panes::projects::add_workspace(s, None, tx),
        Picked::ReadAgain => {}
    }
}

/// Asks the poll for a fresh read of the registry, unless one is on its
/// way already.
fn read_again(s: &mut App) {
    let held = &s.data.projects;
    if held.list_pending.is_none() && !held.refresh_due {
        Shown::quiet(&mut s.data.projects).refresh_due = true;
    }
    s.wake_for_poll();
}

/// Brings the box in the window `which` up to what the registry says now.
/// Returns whether its rows changed.
///
/// The keyboard stays on the row it was on, found by what the row picks,
/// not by its place: a workspace added above it, or a count that changed,
/// leaves Return on the same workspace. When that workspace has gone, the
/// keyboard is on no row, and stays on none through later changes, so
/// Return opens nothing until the person moves it with Down or Up, points
/// at a row or searches again, rather than landing on whichever workspace
/// comes first. A box that had no row to be on before, while the registry
/// was being read or after Read again, puts the keyboard on its first row,
/// as when it opens.
pub(crate) fn sync(s: &mut App, which: WindowId) -> bool {
    let Some(list) = opened(s, which) else {
        return false;
    };
    let Some(chooser) = list.chooser.as_ref() else {
        return false;
    };
    let now = choices(s);
    if now == chooser.choices {
        return false;
    }
    let kept = selected(list);
    let typed = list.edit.text.clone();
    // The keyboard left a gone workspace's row and nothing has moved it
    // since: no row was picked and the search is as it was then.
    let still_lost = kept.is_none() && chooser.lost.as_ref() == Some(&typed);
    let sections = sections(&now);
    let list = opened_mut(s, which).expect("the open list");
    list.full = sections.clone();
    list.brief = sections;
    list.refresh();
    let mut lost = None;
    if let Some(kept) = kept {
        let found = list
            .picks
            .iter()
            .position(|&at| picks(list, at) == Some(&kept));
        match found {
            Some(at) => list.selected = Some(at),
            None if matches!(kept, Picked::Workspace(_)) => {
                list.selected = None;
                lost = Some(typed);
            }
            None => {}
        }
    } else if still_lost {
        list.selected = None;
        lost = Some(typed);
    }
    list.chooser = Some(Chooser { choices: now, lost });
    true
}

/// What the row the keyboard is on picks.
fn selected(list: &Opened) -> Option<Picked> {
    let at = *list.picks.get(list.selected?)?;
    picks(list, at).cloned()
}

/// What the line at `at` picks, when it is one of the box's rows.
fn picks(list: &Opened, at: usize) -> Option<&Picked> {
    match &list.lines.get(at)?.content {
        Content::Option { row, .. } => match &row.action {
            Pending::NewProject(picked) => Some(picked),
            _ => None,
        },
        Content::Heading(_) => None,
    }
}

/// What the box offers, as a test reads it.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Offers {
    /// Its rows in order, by label and by what picking them does.
    pub(crate) rows: Vec<(String, Picked)>,
    /// What each row says under its label, in the same order.
    pub(crate) details: Vec<Option<String>>,
    /// What it says while it has no rows to offer yet.
    pub(crate) waiting: Option<&'static str>,
    /// The row the keyboard is on, by its place among the rows.
    pub(crate) selected: Option<usize>,
    /// What that row picks.
    pub(crate) picked: Option<Picked>,
}

#[cfg(test)]
impl Opened {
    /// What the box offers now; none for any other list.
    pub(crate) fn chooser_offers(&self) -> Option<Offers> {
        let chooser = self.chooser.as_ref()?;
        let options: Vec<&Choice> = self
            .lines
            .iter()
            .filter_map(|line| match &line.content {
                Content::Option { row, .. } => Some(row),
                Content::Heading(_) => None,
            })
            .collect();
        let rows = options
            .iter()
            .filter_map(|row| match &row.action {
                Pending::NewProject(picked) => Some((row.label.clone(), picked.clone())),
                _ => None,
            })
            .collect();
        Some(Offers {
            rows,
            details: options.iter().map(|row| row.detail.clone()).collect(),
            waiting: chooser.waiting(),
            selected: self.selected,
            picked: selected(self),
        })
    }
}

/// What the box open over the window `which` offers; none while no box is
/// open there.
#[cfg(test)]
pub(crate) fn offers(s: &App, which: WindowId) -> Option<Offers> {
    opened(s, which)?.chooser_offers()
}
