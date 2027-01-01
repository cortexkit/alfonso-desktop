//! A workspace's folder on a paired computer, changed from that computer's
//! row in the workspace's Folders: Change… opens a menu to choose another
//! folder there, in the computer's own folder browser, or to have none,
//! and a review under the row names the computer and the folder before its
//! last button sends the change. This computer's own folder row keeps its
//! menu as it was.
//!
//! The row allows a change only from what the computer's current list says
//! of the workspace: a folder, or explicitly none. Choosing needs the
//! computer to share browsing its folders and setting the folder; clearing
//! needs setting alone. The last press sends nothing if the list no longer
//! says what the review was made on: the change needs a new review.

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::projects::paired::{self as said, Change};
use alfonso_core::wire::Op;
use alfonso_core::wire::conn::DetailsCatalog;
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::{PairedStop, Pending, Write};
use rune::{El, Tx, col, row};

use super::computers::{Known, words};
use super::draw::{Tone, button, path_line};
use super::paired::{self, Out, Picked, Start};
use super::*;
use crate::menu;
use crate::shown::Shown;
use crate::source::project_computers::offer_now;
use crate::ui::scale::{META, S6, S8, TEXT};

/// The review of a paired computer's workspace folder change.
pub(super) struct Review {
    pub(super) window: WindowId,
    pub(super) pane: u64,
    machine: String,
    /// The pairing and link the review was made on.
    fingerprint: String,
    link: u64,
    /// The offers it was made on. A review of a folder chosen over them
    /// goes once they no longer stand, even if the same link offers them
    /// again.
    on: DetailsCatalog,
    /// Which observation the currently drawn controls belong to. This can
    /// change without changing the paired computer or its folder path.
    receipt: Option<u64>,
    /// Numbers the review, so a press drawn for one never acts on another
    /// that replaced it.
    review: u64,
    workspace: String,
    /// The folder the computer listed for the workspace when the change
    /// was asked for; `None` for explicitly none.
    from: Option<String>,
    /// The folder chosen, or `None` to have none.
    to: Option<String>,
    /// The number of the Project form that asked for this review, for a
    /// new project folder in a workspace with none; `None` for a review
    /// opened from the workspace's own row.
    form: Option<u64>,
}

/// What Change… on a paired computer's folder row offers.
struct Changes {
    /// Another folder, chosen in the computer's folder browser.
    choose: bool,
    /// No folder.
    clear: bool,
}

/// The workspace's folder as the paired computer `machine`'s current list
/// gives it: `Some(None)` for explicitly none, `None` where the list
/// doesn't hold the workspace or doesn't say.
fn root<'a>(s: &'a App, machine: &str, workspace: &str) -> Option<Option<&'a str>> {
    s.data
        .project_computers
        .current(machine)?
        .workspaces
        .iter()
        .flatten()
        .find(|row| row.workspace_id.as_deref() == Some(workspace))?
        .root
        .as_ref()
        .map(Option::as_deref)
}

/// What Change… on the paired computer `machine`'s row of `workspace`
/// offers now; none where the row has no Change….
fn changes(s: &App, machine: &str, workspace: &str) -> Option<Changes> {
    if s.panes.projects.prompted_write_pending() {
        return None;
    }
    offered_changes(s, machine, workspace)
}

fn offered_changes(s: &App, machine: &str, workspace: &str) -> Option<Changes> {
    let known = Known::new(s);
    let reach = paired::reach(s, &known, machine)?;
    reach.binding.as_ref()?;
    let offered = |op| offer_now(&s.data, &reach.fingerprint, op) == Offer::Shared;
    if !offered(Op::ProjectsEnumerate) || !offered(Op::ProjectSetWorkspaceRoot) {
        return None;
    }
    let browse = offered(Op::CoreFolderBrowse);
    match root(s, machine, workspace)? {
        Some(_) => Some(Changes {
            choose: browse,
            clear: true,
        }),
        None if browse => Some(Changes {
            choose: true,
            clear: false,
        }),
        None => None,
    }
}

/// A pending paired folder change or approval keeps the folder controls on the same
/// workspace page visible. It still blocks opening another folder menu.
pub(super) fn keeps_folder_controls(s: &App, workspace: &str) -> bool {
    matches!(&s.panes.projects.sending,
        Some(Target::PairedWorkspaceFolder(_, shown)) if shown == workspace)
        || super::paired_approval::keeps_workspace_controls(s, workspace)
}

/// The name this computer's list gives workspace `workspace`.
fn workspace_name(s: &App, workspace: &str) -> String {
    s.data
        .projects
        .registry
        .as_ref()
        .and_then(|list| {
            list.workspaces
                .iter()
                .flatten()
                .find(|row| row.workspace_id.as_deref() == Some(workspace))
        })
        .map(|row| row.name.clone())
        .unwrap_or_default()
}

/// Whether the window `which` shows workspace `workspace` picked in pane
/// `pane`.
fn shows(s: &App, which: WindowId, pane: u64, workspace: &str) -> bool {
    s.windows.has(which)
        && s.windows.get(which).panes.projects.cursor.as_ref()
            == Some(&Pick::Workspace(workspace.into()))
        && visible(s, which) == Some(pane)
}

/// The review open in `pane` of the window `which`.
fn review_in(s: &App, which: WindowId, pane: u64) -> Option<&Review> {
    s.panes
        .projects
        .folder_review
        .as_ref()
        .filter(|review| review.window == which && review.pane == pane)
}

/// The paired computer `machine`'s row of `workspace` in `pane`, with its
/// Change… where it has one, then its review and what the last change
/// there came to.
pub(super) fn peer(
    s: &InWindow,
    pane: u64,
    workspace: &str,
    peer: &super::computers::Peer<'_>,
) -> El {
    let machine = peer.machine;
    let change = if keeps_folder_controls(s, workspace) {
        offered_changes(s, machine, workspace)
    } else {
        changes(s, machine, workspace)
    };
    let change = change.map(|_| {
        button(
            s,
            pane,
            "Change\u{2026}",
            Action::PeerFolderMenu {
                machine: machine.to_owned(),
                workspace: workspace.to_owned(),
            },
            Tone::Plain,
            true,
        )
        .label(format!("Change folder, {}", peer.label))
    });
    let change = match super::paired_approval::draw_workspace(s, machine, workspace) {
        Some(approve) => Some(
            row()
                .gap(S6)
                .center_y()
                .children(change)
                .child(super::paired_approval::button(s, pane, approve)),
        ),
        None => change,
    };
    let review = review_in(s, s.id(), pane)
        .filter(|review| review.machine == machine && review.workspace == workspace)
        .map(|review| draw_review(s, pane, &peer.label, review));
    let target = Target::PairedWorkspaceFolder(machine.to_owned(), workspace.to_owned());
    col()
        .w_full()
        .min_w(0.)
        .child(super::computers::workspace_peer(s, peer, change))
        .children(review)
        .children(super::draw::feedback(s, pane, &target))
}

/// The review under the row: the computer and the folder it would have,
/// what clearing it leaves, and Cancel and the last button.
fn draw_review(s: &InWindow, pane: u64, label: &str, review: &Review) -> El {
    let p = &s.palette;
    let sending = s.panes.projects.sending.is_some();
    let to = match &review.to {
        Some(path) => path_line(s, path),
        None => words(rules::NO_FOLDER, TEXT, p.ink),
    };
    col()
        .key("projects-folder-review")
        .w_full()
        .min_w(0.)
        .gap(S6)
        .pl(forms::VALUE_INDENT)
        .pb(S8)
        .child(words(label, TEXT, p.ink_3).min_w(0.).shrink().truncate())
        .child(to)
        .children(review.to.is_none().then(|| {
            words(said::CLEAR_NOTE, META, p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
        }))
        .child(
            // Keyed by the review, so a press held while another replaces
            // it lands on nothing; each button keeps its own key.
            row()
                .key(format!("projects-folder-review-{}", review.review))
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(row().grow(1.).min_w(0.))
                .child(button(
                    s,
                    pane,
                    "Cancel",
                    Action::FolderReviewCancel,
                    Tone::Plain,
                    !sending,
                ))
                .child(button(
                    s,
                    pane,
                    if review.to.is_some() {
                        said::USE_THIS
                    } else {
                        said::USE_NONE
                    },
                    Action::FolderReviewUse(review.review),
                    Tone::Strong,
                    !sending,
                )),
        )
}

/// The review of `workspace`'s folder on the paired computer `machine`,
/// where a Project form asked for one, drawn under the form's Workspace
/// row as the workspace's own page draws it.
pub(super) fn form_review(s: &InWindow, pane: u64, machine: &str, workspace: &str) -> Option<El> {
    let review = review_in(s, s.id(), pane)
        .filter(|review| review.machine == machine && review.workspace == workspace)?;
    let label = Known::new(s).peer(machine).unwrap_or_default().to_owned();
    Some(draw_review(s, pane, &label, review))
}

/// Whether `review` is the one a Project form asked for under itself: in
/// the form's window and pane, for its workspace on the computer it picked.
pub(super) fn under_form(review: &Review, form: &Form) -> bool {
    review.form == Some(form.number)
        && review.window == form.window
        && review.pane == form.pane
        && form
            .picked()
            .is_some_and(|picked| picked.machine == review.machine)
        && matches!(&form.kind, FormKind::Project { workspace, .. } if *workspace == review.workspace)
}

/// Marks the review open in `pane` of the window `which` as asked for by
/// the Project form numbered `form`.
pub(super) fn ask_for_form(s: &mut App, which: WindowId, pane: u64, form: u64) {
    if review_in(s, which, pane).is_some() {
        let review = s
            .panes
            .projects
            .folder_review
            .as_mut()
            .expect("checked the review");
        review.form = Some(form);
    }
}

/// The number of the Project form that asked for the review of the
/// change `target` open in `pane` of the window `which`, if a form did.
pub(super) fn asked_by(s: &App, which: WindowId, pane: u64, target: &Target) -> Option<u64> {
    let Target::PairedWorkspaceFolder(machine, workspace) = target else {
        return None;
    };
    review_in(s, which, pane)
        .filter(|review| review.machine == *machine && review.workspace == *workspace)?
        .form
}

/// The number of the Project form a review open now was asked for by.
pub(super) fn open_for_form(s: &App) -> Option<u64> {
    s.panes.projects.folder_review.as_ref()?.form
}

/// The number of the review open under `form`, as [`under_form`] finds
/// it.
pub(super) fn under_form_number(s: &App, form: &Form) -> Option<u64> {
    s.panes
        .projects
        .folder_review
        .as_ref()
        .filter(|review| under_form(review, form))
        .map(|review| review.review)
}

/// The controls of [`form_review`], in the order Tab reaches them.
pub(super) fn form_review_controls(
    s: &App,
    which: WindowId,
    pane: u64,
    machine: &str,
    workspace: &str,
) -> Vec<(String, Option<Action>)> {
    match review_in(s, which, pane)
        .filter(|review| review.machine == machine && review.workspace == workspace)
    {
        Some(review) if s.panes.projects.sending.is_none() => [
            Action::FolderReviewCancel,
            Action::FolderReviewUse(review.review),
        ]
        .into_iter()
        .map(|action| (action.id(), Some(action)))
        .collect(),
        _ => Vec::new(),
    }
}

/// The row's controls in `pane` of the window `which`, in the order Tab
/// reaches them.
pub(super) fn controls(
    s: &App,
    which: WindowId,
    pane: u64,
    workspace: &str,
) -> Vec<(String, Option<Action>)> {
    let mut keys = Vec::new();
    let known = Known::new(s);
    for candidate in known.candidates() {
        if changes(s, candidate.machine, workspace).is_some() {
            let action = Action::PeerFolderMenu {
                machine: candidate.machine.to_owned(),
                workspace: workspace.to_owned(),
            };
            keys.push((action.id(), Some(action)));
        }
        if let Some(action) = super::paired_approval::workspace(s, candidate.machine, workspace) {
            keys.push((action.id(), Some(action)));
        }
        if let Some(review) = review_in(s, which, pane)
            .filter(|review| review.machine == candidate.machine && review.workspace == workspace)
            && s.panes.projects.sending.is_none()
        {
            for action in [
                Action::FolderReviewCancel,
                Action::FolderReviewUse(review.review),
            ] {
                keys.push((action.id(), Some(action)));
            }
        }
    }
    keys
}

/// Change… pressed on the paired computer `machine`'s row of `workspace`:
/// its menu, to choose another folder there or to have none.
pub(super) fn menu(s: &mut App, pane: u64, machine: &str, workspace: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !shows(s, window, pane, workspace) {
        return;
    }
    let Some(changes) = changes(s, machine, workspace) else {
        return;
    };
    // What the computer lists for the workspace as the person asks for a
    // change: the review is made on it.
    let Some(from) = root(s, machine, workspace).map(|root| root.map(str::to_owned)) else {
        return;
    };
    let Some(on) = offers_now(s, machine) else {
        return;
    };
    let chosen = (machine.to_owned(), workspace.to_owned(), from.clone());
    let mut choose = menu::Item::action(rules::CHOOSE_FOLDER, move |s, tx| {
        choose_folder(s, pane, &chosen.0, &chosen.1, chosen.2, tx);
    });
    choose.disabled = !changes.choose;
    let mut items = vec![choose];
    if changes.clear {
        let machine = machine.to_owned();
        let workspace = workspace.to_owned();
        items.push(menu::Item::action(rules::NO_FOLDER, move |s, tx| {
            let which = s.windows.id_of(tx.window_key());
            let proposed = Proposed {
                machine,
                workspace,
                from,
                to: None,
                on,
            };
            review(s, which, pane, proposed, tx);
        }));
    }
    menu::Opened::new(
        Action::PeerFolderMenu {
            machine: machine.into(),
            workspace: workspace.into(),
        }
        .id(),
        "Folder",
        items,
    )
    .show(s, tx);
}

/// "Choose a folder…" in a paired row's menu: the computer's folder
/// browser opens, for the workspace whose folder there was `from` when
/// Change… was pressed.
fn choose_folder(
    s: &mut App,
    pane: u64,
    machine: &str,
    workspace: &str,
    from: Option<String>,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    if !shows(s, window, pane, workspace)
        || s.windows.get(window).gate.looks_only()
        || !changes(s, machine, workspace).is_some_and(|changes| changes.choose)
    {
        return;
    }
    let known = Known::new(s);
    let Some(reach) = paired::reach(s, &known, machine) else {
        return;
    };
    let picked = Picked {
        machine: machine.to_owned(),
        fingerprint: reach.fingerprint,
        link: reach.binding.as_ref().map(|binding| binding.number),
        label: reach.label,
    };
    let name = workspace_name(s, workspace);
    super::browse::open_for_row(s, pane, picked, (workspace, &name), from, tx);
}

/// Whether a browser opened from the paired computer `machine`'s row of
/// `workspace` in `pane` of the window `which` still stands: the page
/// still shows the workspace, the row still offers choosing a folder, and
/// the computer's list still gives the workspace the folder `from`.
pub(super) fn row_stands(
    s: &App,
    which: WindowId,
    pane: u64,
    machine: &str,
    workspace: &str,
    from: Option<&str>,
) -> bool {
    shows(s, which, pane, workspace)
        && changes(s, machine, workspace).is_some_and(|changes| changes.choose)
        && root(s, machine, workspace) == Some(from)
}

/// A review about to open: the computer and workspace, the folder the
/// computer listed for it when the change was asked for (`None` for none),
/// and the folder chosen (`None` to have none).
pub(super) struct Proposed {
    pub(super) machine: String,
    pub(super) workspace: String,
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    /// The offers the folder was chosen over, or the change asked for.
    pub(super) on: DetailsCatalog,
}

/// Opens the review `proposed` under its computer's row, in `pane` of the
/// window `which`.
pub(super) fn review(s: &mut App, which: WindowId, pane: u64, proposed: Proposed, tx: &mut Tx) {
    let Proposed {
        machine,
        workspace,
        from,
        to,
        on,
    } = proposed;
    if !shows(s, which, pane, &workspace) || changes(s, &machine, &workspace).is_none() {
        return;
    }
    let known = Known::new(s);
    let Some((fingerprint, Some(binding))) =
        paired::reach(s, &known, &machine).map(|reach| (reach.fingerprint, reach.binding))
    else {
        return;
    };
    let receipt = s
        .data
        .details_actions
        .offers
        .receipt(&fingerprint, &binding);
    let state = &mut *s.panes.projects;
    state.feedback.remove(&Target::PairedWorkspaceFolder(
        machine.clone(),
        workspace.clone(),
    ));
    state.reviews += 1;
    state.folder_review = Some(Review {
        window: which,
        pane,
        machine,
        fingerprint,
        link: binding.number,
        on,
        receipt,
        review: state.reviews,
        workspace,
        from,
        to,
        form: None,
    });
    crate::ui::focus_when_shown(tx, Action::FolderReviewUse(0).id());
}

/// The review's Cancel: it closes, and the keyboard goes back to the row's
/// Change….
pub(super) fn cancel(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(review) = review_in(s, window, pane) else {
        return false;
    };
    if s.panes.projects.sending.is_some() {
        return false;
    }
    let change = Action::PeerFolderMenu {
        machine: review.machine.clone(),
        workspace: review.workspace.clone(),
    }
    .id();
    s.panes.projects.folder_review = None;
    crate::ui::focus_when_shown(tx, change);
    true
}

/// Whether the change the review `target` names still stands on what the
/// review was made on: the computer's current list gives the workspace the
/// folder it did then.
pub(super) fn source_holds(s: &App, target: &Target) -> bool {
    let Target::PairedWorkspaceFolder(machine, workspace) = target else {
        return false;
    };
    s.panes
        .projects
        .folder_review
        .as_ref()
        .is_some_and(|review| {
            review.machine == *machine
                && review.workspace == *workspace
                && root(s, machine, workspace) == Some(review.from.as_deref())
        })
}

/// Whether the review the change `target` was pressed in is still open in
/// `pane` of the window `which`, on its workspace's page.
pub(super) fn review_stands(s: &App, which: WindowId, pane: u64, target: &Target) -> bool {
    let Target::PairedWorkspaceFolder(machine, workspace) = target else {
        return false;
    };
    review_in(s, which, pane)
        .is_some_and(|review| review.machine == *machine && review.workspace == *workspace)
        && shows(s, which, pane, workspace)
}

/// The review's last button: the change goes to the computer named, once
/// its list still gives the workspace the folder the review was made on.
/// Otherwise nothing is sent, and the change needs a new review.
pub(super) fn send(s: &mut App, pane: u64, drawn: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    // A press counts only for the review it was drawn for, in a window
    // that shows it uncovered.
    let Some(review) = review_in(s, window, pane).filter(|review| review.review == drawn) else {
        return;
    };
    if s.panes.projects.sending.is_some()
        || !shows(s, window, pane, &review.workspace)
        || !paired::shown_uncovered(s, window, pane)
    {
        return;
    }
    let machine = review.machine.clone();
    let workspace = review.workspace.clone();
    let target = Target::PairedWorkspaceFolder(machine.clone(), workspace.clone());
    let known = Known::new(s);
    let reach = paired::reach(s, &known, &machine);
    let label = reach
        .as_ref()
        .map(|reach| reach.label.clone())
        .unwrap_or_default();
    if !source_holds(s, &target) {
        let state = &mut *s.panes.projects;
        state.folder_review = None;
        state.feedback.insert(
            target,
            Feedback {
                detail_agent: None,
                words: said::folder_changed(&label),
                retry: None,
                cannot_ask_first: None,
            },
        );
        return;
    }
    let Some((fingerprint, Some(binding))) = reach.map(|reach| (reach.fingerprint, reach.binding))
    else {
        return;
    };
    if review.fingerprint != fingerprint
        || review.link != binding.number
        || review.receipt
            != s.data
                .details_actions
                .offers
                .receipt(&fingerprint, &binding)
    {
        return;
    }
    let write = Write::workspace_root(&workspace, review.to.as_deref(), Some(&outbox::new_id()));
    paired::start(
        s,
        tx,
        Start {
            target,
            window,
            pane,
            machine,
            fingerprint,
            binding,
            pending: Pending::one(write),
        },
    );
}

/// How the change pressed in the review ended. The review closes, and the
/// row says what came of it, while the review was still open.
pub(super) fn written(s: &mut App, out: &Out, pending: &Pending, result: &Result<(), PairedStop>) {
    let Target::PairedWorkspaceFolder(machine, workspace) = &out.target else {
        return;
    };
    let Some(review) = review_in(s, out.window, out.pane)
        .filter(|review| review.machine == *machine && review.workspace == *workspace)
    else {
        return;
    };
    let name = workspace_name(s, workspace);
    let known = Known::new(s);
    let label = known.peer(machine).unwrap_or_default().to_owned();
    let change = Change::Folder {
        workspace: &name,
        set: review.to.is_some(),
    };
    let said = match result {
        Ok(()) => change.done(&label, said::awaits_approval(pending)),
        Err(PairedStop::Cancelled) => return,
        Err(PairedStop::Unsent) => said::unsent(&label),
        Err(PairedStop::Refused(refusal)) => {
            change.refused(Op::ProjectSetWorkspaceRoot, &label, refusal)
        }
        Err(PairedStop::Failed(_)) => change.uncertain(Op::ProjectSetWorkspaceRoot, &label),
    };
    let state = &mut *s.panes.projects;
    state.folder_review = None;
    state.feedback.insert(
        out.target.clone(),
        Feedback {
            detail_agent: None,
            words: said,
            retry: None,
            cannot_ask_first: None,
        },
    );
}

/// The offers the paired computer `machine` shares over its link now.
fn offers_now(s: &App, machine: &str) -> Option<DetailsCatalog> {
    let known = Known::new(s);
    let reach = paired::reach(s, &known, machine)?;
    let binding = reach.binding?;
    Shown::peek(&s.data.details_actions)
        .offers
        .catalog(&reach.fingerprint, &binding)
        .cloned()
}

/// Drops the open review once what it was made on no longer holds: its
/// pairing or link changed; for a folder chosen there, the offers it was
/// chosen over no longer stand, even where the same link offers them
/// again; for clearing, the computer withdrew what it needs. The review
/// stays while the change is being sent. Reports any change to the review
/// or its controls.
pub(super) fn settle(s: &mut App) -> bool {
    let Some(review) = s.panes.projects.folder_review.as_ref() else {
        return false;
    };
    if s.panes.projects.paired_out.is_some() {
        return false;
    }
    let known = Known::new(s);
    let reach = paired::reach(s, &known, &review.machine);
    let binding = reach.as_ref().and_then(|reach| reach.binding.as_ref());
    let mut needed = vec![Op::ProjectsEnumerate, Op::ProjectSetWorkspaceRoot];
    if review.to.is_some() {
        needed.push(Op::CoreFolderBrowse);
    }
    let holds = reach
        .as_ref()
        .is_some_and(|reach| reach.fingerprint == review.fingerprint)
        && binding.is_some_and(|binding| {
            binding.number == review.link
                && match review.to {
                    // A folder chosen there stands only on the offers it
                    // was chosen over.
                    Some(_) => needed
                        .into_iter()
                        .all(|op| review.on.offer(binding, op) == Offer::Shared),
                    // Clearing chose nothing there: it goes only once the
                    // computer withdraws what it needs, not while it
                    // reconnects.
                    None => needed
                        .into_iter()
                        .all(|op| offer_now(&s.data, &review.fingerprint, op) != Offer::Absent),
                }
        });
    if holds {
        // A clear review may survive a reconnect, but a mouse-down on the
        // former session's button must not become a press on the new one.
        let receipt = binding.and_then(|link| {
            s.data
                .details_actions
                .offers
                .receipt(&review.fingerprint, link)
        });
        if receipt == review.receipt {
            return false;
        }
        let state = &mut *s.panes.projects;
        state.reviews += 1;
        let review = state.folder_review.as_mut().expect("checked the review");
        review.review = state.reviews;
        review.receipt = receipt;
        return true;
    }
    s.panes.projects.folder_review = None;
    true
}

/// The review's number, for a test.
#[cfg(test)]
pub(super) fn number_of(review: &Review) -> u64 {
    review.review
}
