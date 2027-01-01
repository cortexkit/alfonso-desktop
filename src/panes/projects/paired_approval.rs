//! A paired folder is approved through the computer that listed it. The
//! computer confirms the exact path on the device the person is using.
//! An unanswered call only refreshes that computer's list; it never retries.

use super::computers::{Known, Peer, Row};
use super::paired::{self, Made, Out, Start};
use super::{Action, App, InWindow, Pick, Target, WindowId, bring, draw, narrow};
use crate::source::project_computers::offer_now;
use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::projects::{PairedStop, Pending, Write};
use rune::{El, Tx};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Folder {
    pick: Pick,
    machine: String,
    label: String,
    fingerprint: String,
    link: u64,
    offers: u64,
    read: u64,
    path: String,
    /// A project folder gets a new registration each time it is added.
    /// A workspace folder is identified by its file id instead.
    identity: String,
}

impl Folder {
    #[cfg(test)]
    pub(super) fn machine_for_test(&self) -> &str {
        &self.machine
    }

    // Both pointer capture and keyboard focus must end when a fresh
    // listing or a replacement connection puts another folder here.
    pub(super) fn key(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        format!("projects-button-approve-on-{:016x}", h.finish())
    }

    fn new(s: &App, machine: &str, pick: &Pick, root: Option<&str>) -> Option<Self> {
        let known = Known::new(s);
        let reach = paired::reach(s, &known, machine)?;
        let binding = reach.binding?;
        if !matches!(reach.link, LinkAnswer::Ready(_)) || reach.label.trim().is_empty() {
            return None;
        }
        let (read, listing) =
            s.data
                .project_computers
                .approval_listing(machine, &reach.fingerprint, &binding)?;
        let (op, path, identity) =
            alfonso_core::panes::projects::paired::approval::subject(listing, pick, root)?;
        if [Op::ProjectsEnumerate, op]
            .into_iter()
            .any(|op| offer_now(&s.data, &reach.fingerprint, op) != Offer::Shared)
        {
            return None;
        }
        let offers = s
            .data
            .details_actions
            .offers
            .receipt(&reach.fingerprint, &binding)?;
        Some(Self {
            pick: pick.clone(),
            machine: machine.into(),
            label: reach.label,
            fingerprint: reach.fingerprint,
            link: binding.number,
            offers,
            read,
            path: path.into(),
            identity: identity.into(),
        })
    }

    fn current(&self, s: &App, window: WindowId, pane: u64) -> bool {
        if !paired::shown_uncovered(s, window, pane)
            || s.panes.projects.form_in(window, pane).is_some()
            || s.panes.projects.folder_review.is_some()
            || s.data.projects.failed
            || s.data.projects.refresh_due
            || s.data.projects.list_pending.is_some()
        {
            return false;
        }
        let state = s.windows.get(window);
        let view = &state.panes.projects;
        state.menu.is_none()
            && view.cursor.as_ref() == Some(&self.pick)
            && (view.opened || !narrow(s, window, pane))
            && bring::view(s, window, pane).is_none()
            && super::selection(s, window).is_some()
            && Self::new(s, &self.machine, &self.pick, Some(&self.path)).as_ref() == Some(self)
    }
}

pub(super) fn needs_approval(peer: &Peer<'_>) -> bool {
    matches!(&peer.row, Row::Folders{folders,stale:false} if folders.iter().any(|folder| folder.can_approve()))
}

fn action(s: &App, machine: &str, pick: Pick, root: Option<&str>) -> Option<Action> {
    if s.panes.projects.prompted_write_pending() || s.panes.projects.folder_review.is_some() {
        return None;
    }
    offered(s, machine, &pick, root)
}

fn offered(s: &App, machine: &str, pick: &Pick, root: Option<&str>) -> Option<Action> {
    Some(Action::ApproveThere(Box::new(Folder::new(
        s, machine, pick, root,
    )?)))
}

pub(super) fn project(s: &App, machine: &str, id: &str, path: &str) -> Option<Action> {
    action(s, machine, Pick::Project(id.into()), Some(path))
}

pub(super) fn workspace(s: &App, machine: &str, id: &str) -> Option<Action> {
    action(s, machine, Pick::Workspace(id.into()), None)
}

/// Keeps the folder controls in place, without offering another write. The
/// action list used by the keyboard still comes from `project` or `workspace`.
fn waiting(s: &App, machine: &str, pick: &Pick, path: Option<&str>) -> Option<Action> {
    let Some(Target::PairedApproval(folder)) = &s.panes.projects.sending else {
        return None;
    };
    if folder.machine == machine
        && &folder.pick == pick
        && path.is_none_or(|path| folder.path == path)
    {
        Some(Action::ApproveThere(folder.clone()))
    } else {
        offered(s, machine, pick, path)
    }
}

pub(super) fn keeps_workspace_controls(s: &App, workspace: &str) -> bool {
    matches!(&s.panes.projects.sending, Some(Target::PairedApproval(folder))
        if matches!(&folder.pick, Pick::Workspace(id) if id == workspace))
}

pub(super) fn draw_project(s: &App, machine: &str, id: &str, path: &str) -> Option<Action> {
    project(s, machine, id, path)
        .or_else(|| waiting(s, machine, &Pick::Project(id.into()), Some(path)))
}

pub(super) fn draw_workspace(s: &App, machine: &str, id: &str) -> Option<Action> {
    workspace(s, machine, id).or_else(|| waiting(s, machine, &Pick::Workspace(id.into()), None))
}

pub(super) fn project_controls(s: &App, id: &str) -> Vec<Action> {
    let known = Known::new(s);
    let mut keys = Vec::new();
    for peer in known.project_rows(s, id) {
        if let Row::Folders {
            folders,
            stale: false,
        } = peer.row
        {
            for folder in folders {
                if folder.can_approve()
                    && let Some(control) = project(s, peer.machine, id, folder.path)
                {
                    keys.push(control);
                }
            }
        }
    }
    keys
}

pub(super) fn button(s: &InWindow, pane: u64, action: Action) -> El {
    let Action::ApproveThere(folder) = &action else {
        unreachable!()
    };
    let label = format!("Approve {} on {}", folder.path, folder.label);
    draw::button(
        s,
        pane,
        "Approve…",
        action,
        draw::Tone::Strong,
        !s.panes.projects.prompted_write_pending(),
    )
    .label(label)
}

pub(super) fn approve(s: &mut App, pane: u64, folder: Box<Folder>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat()
        || s.panes.projects.prompted_write_pending()
        || !folder.current(s, window, pane)
    {
        return;
    }
    let Some(binding) = s.data.computer_bindings.get(&folder.fingerprint).cloned() else {
        return;
    };
    let write = match &folder.pick {
        Pick::Project(_) => Write::approve_paired_root(&folder.path, &folder.identity),
        Pick::Workspace(id) => Write::approve_workspace_root(id, &folder.path, &folder.identity),
        _ => return,
    };
    let start = Start {
        window,
        pane,
        machine: folder.machine.clone(),
        fingerprint: folder.fingerprint.clone(),
        binding,
        pending: Pending::one(write),
        target: Target::PairedApproval(folder),
    };
    if paired::start(s, tx, start) {
        s.panes.projects.made = None;
    }
}

pub(super) fn may_send(s: &App, out: &Out, folder: &Folder) -> bool {
    crate::gate::now(s).saturating_duration_since(out.pressed) <= alfonso_core::gate::EXPIRY
        && folder.current(s, out.window, out.pane)
}

pub(super) fn written(s: &mut App, out: &Out, folder: &Folder, result: &Result<(), PairedStop>) {
    if !paired::shown_uncovered(s, out.window, out.pane)
        || s.windows.get(out.window).panes.projects.cursor.as_ref() != Some(&folder.pick)
    {
        return;
    }
    let Some(words) =
        alfonso_core::panes::projects::paired::approval::problem(&folder.label, result)
    else {
        return;
    };
    s.panes.projects.made = Some(Made {
        window: out.window,
        pane: out.pane,
        words,
        hire: None,
    });
}
