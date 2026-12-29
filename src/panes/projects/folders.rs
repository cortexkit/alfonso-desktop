//! A new project whose folder the computer makes, in the Project form of a
//! workspace that is already there: the app's side of core's
//! `panes::projects::folders`. This file keeps what the form holds for it,
//! sends what core's rules return, each once and only on a press the input
//! gate lets through, and hands back what came back. Its drawing is in
//! [`draw`] and [`job`].
//!
//! A job outlives its form: [`Jobs`] holds every job of the app session,
//! and the form for a workspace and computer that has a live job, or an Add
//! whose answer never came, shows that instead of a new form. The Add
//! project entry opens it again, in whichever window asks.

mod draw;
mod job;
mod scenes;

use alfonso_core::computer_labels::Called;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use alfonso_core::gate::{Operation, PickToken};
use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::projects::folders::{
    NewSource, Note, StartWith,
    draft::{self, Draft, Refusal},
    jobs::{Answered, Attempt, ClonePause, Computer, Demand, JobRef, Owner, Shown as Stage, View},
    root::{self, First, Parent, Root, Step, Then},
    vault::Rechecked,
};
use alfonso_core::panes::projects::paired::cannot_confirm;
use alfonso_core::wire::{
    Op, outbox,
    projects::{
        Pending, Write,
        folder_jobs::{Answer, FailReason, JobState, Lost, Unconfirmed},
    },
    settings::lifecycle::OperatorPrompt,
};
use rune::{FileDialogOptions, TextEdit, Tx};
use tokio::task::AbortHandle;

use super::computers::Known;
use super::paired::{Listed, Picked};
use super::*;
use crate::menu;
use crate::shown::Shown;
use crate::source::project_folders::{self as source, Event, To, VaultAnswer, WatchChange};
use crate::source::projects::paired::Destination;
use crate::source::reach::WritePlace;

/// The keys of the Address and Name fields, which tests type into.
#[cfg(test)]
pub(super) use draw::{ADDRESS, MENU_WIDEST, NAME};
pub(super) use draw::{LABEL, NAME_PLACEHOLDER, fields, start_field};
pub(super) use job::page as job_page;
pub(crate) use scenes::FOLDER_SCENES;

/// Every folder job of this app session, with the watches that follow them.
#[derive(Default)]
pub(super) struct Jobs {
    pub(super) owner: Owner,
    watches: BTreeMap<Computer, Watching>,
    /// Numbers every watch opened, so an old one's last words are dropped.
    opened: u64,
}

/// A watch open, or opening, on one computer.
struct Watching {
    number: u64,
    task: Option<AbortHandle>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// What one open Project form holds for a folder the computer makes.
#[derive(Default)]
pub(super) struct New {
    pub(super) draft: Draft,
    /// The Name and Address fields, which the draft follows as typed.
    pub(super) name: TextEdit,
    pub(super) address: TextEdit,
    /// Giving the workspace a folder first, when it has none.
    pub(super) parent: Option<Parent>,
    /// For the parent's folder chosen in this computer's picker: the window
    /// that holds what its press authorized, and the token that spends it.
    pick: Option<(WindowId, PickToken)>,
    /// The paired computer's listing read after this one shows the
    /// workspace's folder afresh.
    paired_after: u64,
    /// Add pressed on a GitHub repository, waiting for the accounts to be
    /// read again before it goes.
    waiting: Option<Waiting>,
    /// What the last answer left to say: a refusal, or a job that failed.
    pub(super) note: Option<Note>,
    pub(super) failure_project: Option<String>,
    pub(super) check_clone_access: bool,
    /// The key of the last Add this form sent, which its answer names.
    sent: Option<String>,
    /// Who the GitHub choice last read for.
    caller: Option<String>,
    /// The end of the nearest wait GitHub asked for, as the form was last
    /// drawn: once it passes, the form is drawn again with Check again on.
    waits_until: Option<Instant>,
    /// The chosen installation's clone deadline last seen by the form.
    clone_wait_until: Option<Instant>,
    /// The installation whose clone failed without saying how long to wait.
    clone_failure: Option<u64>,
    /// The paired computer's workspace folder change, held before it
    /// leaves while its list is read afresh. Dropped with the form, which
    /// holds the change back.
    last_check: Option<LastCheck>,
    /// Set only by the sample pictures of a form on this computer, which
    /// have no connection to its daemon: Add is drawn as it would be while
    /// connected. Pressing it still needs a real route, so nothing is sent.
    pub(super) pictured: bool,
    /// How wide the form's value column was last laid out, in points: a menu opened
    /// from a choice in it takes that width. Zero until the form is first laid out.
    pub(super) column: f32,
}

/// A paired computer's workspace folder change that waits for the last,
/// fresh read of that computer's list: it leaves only if that read still
/// gives the workspace an explicit null.
struct LastCheck {
    number: u64,
    attempt: u64,
    step: usize,
    /// The number of the review its press was drawn for.
    review: u64,
    answer: tokio::sync::oneshot::Sender<bool>,
}

impl New {
    /// The form's computer changed: what GitHub read and chose is dropped,
    /// and an Add waiting on it goes nowhere.
    pub(super) fn computer_changed(&mut self) {
        self.draft.computer_changed();
        self.waiting = None;
    }
}

struct Waiting {
    attempt: Attempt,
    review: u64,
    to: To,
}

/// Who the folder jobs are kept for: the CortexKit account this desktop is
/// joined to, or this desktop's own person while it is joined to none.
/// `None` while that isn't known, when every job is parked.
pub(super) fn principal(s: &App) -> Option<String> {
    let id = s.panes.computers.account.folder_principal()?;
    Some(if id == "local" {
        id.to_owned()
    } else {
        format!("joined:{id}")
    })
}

fn installation(form: &Form) -> Option<u64> {
    if form.new.draft.start() != StartWith::GithubRepository {
        return None;
    }
    Some(form.new.draft.github.account()?.installation_id)
}

fn clone_pause(s: &App, form: &Form) -> Option<ClonePause> {
    s.panes.projects.folders.owner.clone_pause(
        &principal(s)?,
        installation(form)?,
        crate::gate::now(s),
    )
}

fn source_pause(s: &App, principal: &str, source: &NewSource) -> Option<ClonePause> {
    s.panes.projects.folders.owner.clone_pause(
        principal,
        source.installation()?,
        crate::gate::now(s),
    )
}

fn clone_blocked(s: &App, principal: &str, source: &NewSource) -> bool {
    source_pause(s, principal, source).is_some()
}

/// A paired computer's jobs are only ever kept for a joined account.
fn may_pair(principal: &str) -> bool {
    principal.starts_with("joined:")
}

/// The workspace a Project form adds to.
pub(super) fn workspace(form: &Form) -> Option<(&str, &str)> {
    match &form.kind {
        FormKind::Project { workspace, name } => Some((workspace, name)),
        FormKind::Workspace => None,
    }
}

/// The computer a form adds to, as a job names it: this one by no machine
/// id, a paired one by its machine id and pairing.
pub(super) fn computer(form: &Form) -> Computer {
    match form.picked() {
        None => Computer {
            machine: String::new(),
            pairing: None,
        },
        Some(picked) => Computer {
            machine: picked.machine.clone(),
            pairing: Some(picked.fingerprint.clone()),
        },
    }
}

/// The name the form's computer goes by in a sentence: this computer by its own
/// name, so a sentence reads "on Studio", where the Computer choice adds "This
/// computer"; the label it shows only while it has no name. A paired computer
/// by the label the Computer choice gives it, which tells apart two of the same
/// name.
pub(super) fn computer_label(s: &App, form: &Form) -> String {
    match form.picked() {
        None => s
            .data
            .computer_names()
            .here()
            .map(Called::label)
            .map_or_else(|| Known::new(s).here().to_owned(), str::to_owned),
        Some(picked) => picked.label.clone(),
    }
}

/// The folder of the form's workspace, as the computer's list last said it.
pub(super) fn root<'a>(s: &'a App, form: &Form) -> Root<'a> {
    let Some((workspace, _)) = workspace(form) else {
        return Root::Unknown;
    };
    let listing = match form.picked() {
        None => form.list(s).and_then(Option::as_ref),
        Some(picked) => match super::paired::listing(s, form, picked) {
            Listed::Ready(listing) => Some(listing),
            Listed::Reading | Listed::Missing => None,
        },
    };
    listing.map_or(Root::Unknown, |listing| {
        Root::in_listing(listing, workspace)
    })
}

/// A paired computer as the place reaches it now, with the link and offers
/// a call would go over: only while its pairing is still `fingerprint`.
fn destination(s: &App, machine: &str, fingerprint: &str) -> Option<Destination> {
    let known = Known::new(s);
    let reach = super::paired::reach(s, &known, machine)?;
    if reach.fingerprint != fingerprint {
        return None;
    }
    let binding = reach.binding?;
    let catalog = Shown::peek(&s.data.details_actions)
        .offers
        .catalog(&reach.fingerprint, &binding)?
        .clone();
    Some(Destination { binding, catalog })
}

/// Where an Add or a cancel to `computer` would go now: this computer while
/// the app is connected to its daemon; a paired one while it offers all four
/// folder-job operations with their kinds on the link the person sees.
pub(super) fn write_route(s: &App, computer: &Computer) -> Option<To> {
    match &computer.pairing {
        None => source::connected(s).then_some(To::Here),
        Some(fingerprint) => {
            let to = destination(s, &computer.machine, fingerprint)?;
            (to.catalog.folder_jobs(&to.binding) == Offer::Shared).then_some(To::Paired(to))
        }
    }
}

/// Where a job's status read or its notices go: a paired computer only
/// while it offers both, even after it stopped offering a change.
fn read_route(s: &App, computer: &Computer) -> Option<To> {
    match &computer.pairing {
        None => source::connected(s).then_some(To::Here),
        Some(fingerprint) => {
            let to = destination(s, &computer.machine, fingerprint)?;
            [Op::ProjectFolderJob, Op::ProjectFolderJobsWatch]
                .into_iter()
                .all(|op| to.catalog.offer(&to.binding, op) == Offer::Shared)
                .then_some(To::Paired(to))
        }
    }
}

/// Whether the form may offer the choices whose folder the computer makes:
/// always on this computer, and on a paired one only for a joined account
/// while it offers all four folder-job operations.
pub(super) fn makes_offered(s: &App, form: &Form) -> bool {
    match form.picked() {
        None => true,
        Some(_) => {
            principal(s).is_some_and(|principal| may_pair(&principal))
                && write_route(s, &computer(form)).is_some()
        }
    }
}

/// What else decides the form's change for a folder the computer makes: who
/// it is for, the workspace's folder, and whether the computer offers the
/// folder jobs. Hashed into the form's review, so a press drawn before any
/// of them changed, even back, counts for nothing.
pub(super) fn reviewed(s: &App, form: &Form, hash: &mut impl Hasher) {
    if workspace(form).is_none() {
        return;
    }
    principal(s).hash(hash);
    match root(s, form) {
        Root::Unknown => 0u8.hash(hash),
        Root::Missing => 1u8.hash(hash),
        Root::Present(root) => root.hash(hash),
    }
    makes_offered(s, form).hash(hash);
    let new = &form.new;
    new.draft.start().hash(hash);
    new.draft.name().text().hash(hash);
    new.draft.address().hash(hash);
    new.draft.block().map(|block| block as u8).hash(hash);
    match new.draft.github.chosen() {
        Some(alfonso_core::panes::projects::folders::NewSource::Github {
            installation_id,
            repository,
        }) => (installation_id, repository).hash(hash),
        _ => 0u8.hash(hash),
    }
    new.parent
        .as_ref()
        .map(|parent| format!("{:?}", parent.step()))
        .hash(hash);
}

/// How long until the app must wake for the folder jobs: a watch to open
/// again, a failed read to send again, or the end of a wait GitHub asked
/// for. One wake, never a timer that runs on.
pub(crate) fn folders_due(s: &App) -> Option<Duration> {
    let principal = principal(s)?;
    let now = crate::gate::now(s);
    s.panes
        .projects
        .folders
        .owner
        .wake(&principal, now)
        .map(|at| at.saturating_duration_since(now))
}

/// The pane's poll for new folders: what came back, the open form kept in
/// step with it, and the calls owed, each sent once. True when anything
/// shown changed.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.project_folders).events);
    let mut changed = !events.is_empty();
    for event in events {
        arrived(s, event);
    }
    changed |= drop_left_review(s);
    changed |= keep_form(s, tx);
    changed |= demand(s);
    changed |= vault_read(s);
    changed
}

fn arrived(s: &mut App, event: Event) {
    let now = crate::gate::now(s);
    match event {
        Event::Connection => {
            if let Some(form) = s.panes.projects.form.as_mut() {
                form.new.draft.github.drop_all();
                form.new.waiting = None;
                // A press drawn over the old connection counts for nothing.
                super::paired::touch(&mut s.panes.projects);
            }
        }
        Event::Vault { ticket, answer } => vault_answer(s, ticket, answer, now),
        Event::Added {
            computer,
            key,
            answer,
        } => {
            let answered = s
                .panes
                .projects
                .folders
                .owner
                .answered(&computer, &key, answer);
            if let Answered::Refused(refusal) = answered {
                refused(s, &key, refusal);
            }
        }
        Event::Status { job, answer } => {
            s.panes.projects.folders.owner.job_read(&job, answer, now);
        }
        Event::Cancelled { job, answer } => {
            s.panes
                .projects
                .folders
                .owner
                .cancel_answered(&job, answer, now);
        }
        Event::Watch {
            computer,
            number,
            change,
        } => {
            if Shown::peek(&s.panes.projects)
                .folders
                .watches
                .get(&computer)
                .is_none_or(|watch| watch.number != number)
            {
                return;
            }
            let jobs = &mut s.panes.projects.folders;
            match change {
                WatchChange::Opened => jobs.owner.watch_opened(&computer),
                WatchChange::Notice => jobs.owner.notice(&computer),
                WatchChange::Ended { clean } => {
                    jobs.watches.remove(&computer);
                    jobs.owner.watch_ended(&computer, clean, now);
                }
            }
        }
        Event::Root { number, listing } => last_read(s, number, listing.as_ref()),
        Event::Readback { job, read, listing } => {
            s.panes
                .projects
                .folders
                .owner
                .readback(&job, read, listing.as_ref());
        }
    }
}

/// The computer refused the Add sent with `key`, with nothing started: the
/// form that sent it, if it is still open, stays editable with every safe
/// value and says why.
fn refused(s: &mut App, key: &str, refusal: Refusal) {
    let Some(form) = s
        .panes
        .projects
        .form
        .as_ref()
        .filter(|form| form.new.sent.as_deref() == Some(key))
    else {
        return;
    };
    let label = computer_label(s, form);
    let there = form.picked().is_some();
    let prompt = match refusal {
        Refusal::NotConfirmed(Unconfirmed::CannotAsk) if !there => {
            s.wake_for_poll();
            s.data.operator_prompt_after_refusal(true).cloned()
        }
        _ => None,
    };
    let form = s.panes.projects.form.as_mut().expect("checked the form");
    form.new.draft.refused(refusal);
    form.new.note = match refusal {
        Refusal::NotConfirmed(why) => {
            let there = there.then_some(label.as_str());
            Some(not_confirmed(why, there, prompt.as_ref()))
        }
        Refusal::GitMissing => Some(draft::git_missing(&label)),
        Refusal::KeyConflict => Some(Note {
            title: draft::KEY_CONFLICT.into(),
            body: None,
            warning: true,
        }),
        Refusal::FolderExists | Refusal::WorkspaceFolderMissing => None,
    };
    super::paired::touch(&mut s.panes.projects);
    if refusal == Refusal::WorkspaceFolderMissing {
        refresh_root(s);
    }
}

/// Why nobody confirmed the folder, for the form that asked for it: on this
/// computer, or on the paired one named `there`, whose own words say which
/// computer couldn't ask. `prompt` is this computer's advice for when it can't,
/// and stands on a line of its own.
fn not_confirmed(why: Unconfirmed, there: Option<&str>, prompt: Option<&OperatorPrompt>) -> Note {
    let (title, body) = match (why, there) {
        (Unconfirmed::CannotAsk | Unconfirmed::NoKey, Some(computer)) => {
            (cannot_confirm(computer, why == Unconfirmed::NoKey), None)
        }
        _ => {
            let first = why.words(None).into_owned();
            let whole = why.words(prompt);
            let advice = whole
                .strip_prefix(first.as_str())
                .unwrap_or_default()
                .trim();
            let advice = (!advice.is_empty()).then(|| advice.to_owned());
            (first, advice)
        }
    };
    Note {
        title,
        body,
        warning: true,
    }
}

/// Reads the form's workspace folder again before asking for one: only an
/// explicit null in that fresh read asks.
fn refresh_root(s: &mut App) {
    let after = Shown::peek(&s.data.project_computers).last_read();
    let state = &mut *s.panes.projects;
    state.serial += 1;
    let read = state.serial;
    let Some(form) = state.form.as_mut() else {
        return;
    };
    form.new.parent = Some(Parent::refresh(read));
    let machine = form.picked().map(|picked| picked.machine.clone());
    match machine {
        None => form.read = read,
        Some(machine) => {
            form.new.paired_after = after;
            crate::source::project_computers::refresh(s, &machine);
        }
    }
    super::paired::touch(&mut s.panes.projects);
    s.wake_for_poll();
}

/// The workspace folder as read after the parent's read numbered `read`
/// went: `None` until that read answered.
fn fresh_root(s: &App, form: &Form, read: u64) -> Option<Option<String>> {
    let (workspace, _) = workspace(form)?;
    let listing = match form.picked() {
        None => {
            if form.read != read {
                return None;
            }
            form.list(s)?.as_ref()
        }
        Some(picked) => {
            let fresh = Shown::peek(&s.data.project_computers)
                .current_after(&picked.machine, form.new.paired_after);
            // Until the paired computer's list is read again, there is
            // nothing fresh to go by.
            Some(fresh?)
        }
    };
    // Kept as words, so the form may be changed while it is held.
    Some(
        match listing.map(|listing| Root::in_listing(listing, workspace)) {
            Some(Root::Missing) => None,
            Some(Root::Present(root)) => Some(root.to_owned()),
            Some(Root::Unknown) | None => Some(String::new()),
        },
    )
}

fn as_root(root: &Option<String>) -> Root<'_> {
    match root.as_deref() {
        None => Root::Missing,
        Some("") => Root::Unknown,
        Some(root) => Root::Present(root),
    }
}

/// Keeps the open form in step with what came back: the workspace folder
/// it is giving the workspace, and a job of its that failed, which leaves
/// the form editable with why. True when the form changed.
fn keep_form(s: &mut App, tx: &mut Tx) -> bool {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return false;
    };
    let mut changed = false;
    // Whoever the GitHub choice read for: another person drops it all.
    let caller = principal(s);
    if form.new.caller != caller {
        let form = s.panes.projects.form.as_mut().expect("checked the form");
        form.new.caller = caller;
        form.new.draft.github.drop_all();
        form.new.waiting = None;
        form.new.clone_failure = None;
        changed = true;
    }
    // The end of a wait GitHub asked for turns Check again on: the one
    // wake at that time finds it passed and draws the form again.
    let until = s
        .panes
        .projects
        .folders
        .owner
        .cooldowns
        .wake(crate::gate::now(s));
    if s.panes
        .projects
        .form
        .as_ref()
        .is_some_and(|form| form.new.waits_until != until)
    {
        s.panes
            .projects
            .form
            .as_mut()
            .expect("checked the form")
            .new
            .waits_until = until;
        changed = true;
    }
    changed |= keep_parent(s, tx);
    changed |= failed_job(s);
    // The same poll that wakes for the deadline redraws the form, without
    // starting a read or a clone. A failed job may have just returned to it.
    let Some(form) = s.panes.projects.form.as_ref() else {
        return changed;
    };
    let pause = match shown_job(s, form) {
        Some((who, view)) if matches!(view.shown, Stage::Unresolved { .. }) => {
            source_pause(s, &who, view.attempt.source())
        }
        Some(_) => None,
        None => clone_pause(s, form),
    };
    let clone_until = pause.map(|pause| pause.until);
    if form.new.clone_wait_until != clone_until {
        let state = &mut *s.panes.projects;
        state
            .form
            .as_mut()
            .expect("checked the form")
            .new
            .clone_wait_until = clone_until;
        super::paired::touch(state);
        changed = true;
    }
    changed
}

/// The workspace folder being given to the form's workspace.
fn keep_parent(s: &mut App, tx: &mut Tx) -> bool {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return false;
    };
    let Some(parent) = form.new.parent.as_ref() else {
        return false;
    };
    let then = match parent.step().clone() {
        Step::Refreshing { read } | Step::FinalCheck { read, .. } | Step::Rereading { read } => {
            let Some(root) = fresh_root(s, form, read) else {
                return false;
            };
            let form = s.panes.projects.form.as_mut().expect("checked the form");
            let parent = form.new.parent.as_mut().expect("checked the parent");
            parent.read(read, as_root(&root))
        }
        Step::Choosing | Step::Review { .. } => {
            // A folder that appeared, or became unknown, ends the change.
            let root = match root(s, form) {
                Root::Missing => None,
                Root::Present(root) => Some(root.to_owned()),
                Root::Unknown => Some(String::new()),
            };
            let chosen = form
                .picked()
                .is_some()
                .then(|| form.workspace_folder.clone())
                .flatten();
            let mut trial = parent.clone();
            let then = trial.listed(as_root(&root));
            if then == Then::Wait && chosen.is_none() {
                return false;
            }
            let form = s.panes.projects.form.as_mut().expect("checked the form");
            let parent = form.new.parent.as_mut().expect("checked the parent");
            match chosen {
                Some(folder) if then == Then::Wait => {
                    form.workspace_folder = None;
                    parent.chose(folder.clone());
                    paired_review(s, folder, tx);
                    return true;
                }
                _ => *parent = trial,
            }
            then
        }
        Step::Writing { .. } => return false,
        Step::Back => {
            s.panes
                .projects
                .form
                .as_mut()
                .expect("checked the form")
                .new
                .parent = None;
            return true;
        }
    };
    follow_parent(s, then);
    true
}

/// The paired computer's folder chosen in its browser goes to that
/// computer's own review of the workspace's folder, under the form.
fn paired_review(s: &mut App, folder: String, tx: &mut Tx) {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return;
    };
    let (Some(picked), Some((workspace, _)), Some(on)) =
        (form.picked(), workspace(form), form.chosen_on.clone())
    else {
        return;
    };
    let proposed = super::paired_folders::Proposed {
        machine: picked.machine.clone(),
        workspace: workspace.to_owned(),
        from: None,
        to: Some(folder),
        on,
    };
    let (window, pane, number) = (form.window, form.pane, form.number);
    super::paired_folders::review(s, window, pane, proposed, tx);
    super::paired_folders::ask_for_form(s, window, pane, number);
}

/// Does what the parent's last read or answer asks.
fn follow_parent(s: &mut App, then: Then) {
    match then {
        Then::Wait | Then::Ask => {}
        Then::Read { read } => {
            if let Some(form) = s.panes.projects.form.as_mut() {
                form.read = read;
            }
        }
        Then::Write { folder } => {
            let sent = write_root(s, &folder);
            if !sent {
                let state = &mut *s.panes.projects;
                state.serial += 1;
                let read = state.serial;
                if let Some(parent) = state
                    .form
                    .as_mut()
                    .and_then(|form| form.new.parent.as_mut())
                {
                    parent.written(false, read);
                }
            }
        }
        Then::Form => {
            // Back to the form: what the picker's press authorized and the
            // folder wasn't set with is given up.
            if let Some((window, token)) = s
                .panes
                .projects
                .form
                .as_mut()
                .and_then(|form| form.new.pick.take())
                && s.windows.has(window)
            {
                s.windows.get_mut(window).gate.cancel_pick(token);
            }
            // So is a paired computer's review of the workspace's folder
            // opened under the form, unless its change is on its way.
            let state = &*s.panes.projects;
            if state.paired_out.is_none()
                && let (Some(form), Some(review)) = (&state.form, &state.folder_review)
                && super::paired_folders::under_form(review, form)
            {
                s.panes.projects.folder_review = None;
            }
        }
    }
    super::paired::touch(&mut s.panes.projects);
    s.wake_for_poll();
}

/// Sends the workspace's folder `folder`, chosen in this computer's
/// picker, spending what the press that opened it authorized.
fn write_root(s: &mut App, folder: &str) -> bool {
    let Some(form) = s.panes.projects.form.as_mut() else {
        return false;
    };
    let Some((window, token)) = form.new.pick.take() else {
        return false;
    };
    let Some((workspace, _)) = workspace(form) else {
        return false;
    };
    let workspace = workspace.to_owned();
    let write = Write::workspace_root(&workspace, Some(folder), Some(&outbox::new_id()));
    let target = Target::WorkspaceFolder(workspace);
    s.windows.has(window)
        && super::actions::send_picked(s, window, token, target, Pending::one(write))
}

/// The workspace folder change for `target` came back: once it was made,
/// the folder is read again for the form, which then shows it.
pub(super) fn root_written(s: &mut App, target: &Target, made: bool) {
    let Target::WorkspaceFolder(id) = target else {
        return;
    };
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut().filter(|form| {
        form.picked().is_none() && workspace(form).is_some_and(|(workspace, _)| workspace == id)
    }) else {
        return;
    };
    let Some(parent) = form.new.parent.as_mut() else {
        return;
    };
    state.serial += 1;
    let then = parent.written(made, state.serial);
    follow_parent(s, then);
}

/// A job of the open form that failed returns to the same form, editable,
/// with every safe value kept, saying why.
fn failed_job(s: &mut App) -> bool {
    let Some(principal) = principal(s) else {
        return false;
    };
    let Some(form) = s.panes.projects.form.as_ref() else {
        return false;
    };
    let Some((workspace, _)) = workspace(form) else {
        return false;
    };
    let computer = computer(form);
    let jobs = &s.panes.projects.folders;
    let Some(view) = jobs.owner.view(&principal, &computer.machine, workspace) else {
        return false;
    };
    let Stage::Job(job) = view.shown else {
        return false;
    };
    let Some(JobState::Failed(reason)) = job.status.map(|status| &status.state) else {
        return false;
    };
    let reason = reason.clone();
    let installation = view.attempt.source().installation();
    let Some(job) = jobs.owner.job_ref(&principal, &computer.machine, workspace) else {
        return false;
    };
    let label = computer_label(s, form);
    let state = &mut *s.panes.projects;
    state.folders.owner.dismiss(&principal, &job);
    let form = state.form.as_mut().expect("checked the form");
    form.new.failure_project = match &reason {
        FailReason::RootKeyExists { project_id } => project_id.clone(),
        _ => None,
    };
    form.new.check_clone_access = matches!(
        &reason,
        FailReason::AccountSignInRequired
            | FailReason::GithubUnavailable
            | FailReason::PermissionNotAccepted
    );
    form.new.draft.failed(&reason);
    form.new.clone_failure = None;
    form.new.note = match (reason, installation) {
        (FailReason::RateLimited { retry_after }, Some(id)) => {
            // Timed notices belong to the account, even in a different form.
            form.new.clone_failure = retry_after.is_none().then_some(id);
            None
        }
        (reason, _) => Some(draft::failure(reason, &label)),
    };
    super::paired::touch(state);
    true
}

/// Sends what the jobs of the person signed in owe: watches to open,
/// status reads and the one list read of a job done. Another person's jobs
/// are parked, and nothing is sent for them.
fn demand(s: &mut App) -> bool {
    let now = crate::gate::now(s);
    let demands = match principal(s) {
        Some(principal) => Shown::quiet(&mut s.panes.projects)
            .folders
            .owner
            .demand(&principal, now),
        None => Vec::new(),
    };
    let changed = !demands.is_empty();
    for demand in demands {
        match demand {
            Demand::Watch(computer) => match read_route(s, &computer) {
                Some(to) => {
                    let jobs = &mut Shown::quiet(&mut s.panes.projects).folders;
                    jobs.opened += 1;
                    let number = jobs.opened;
                    let task = source::watch(s, to, computer.clone(), number);
                    Shown::quiet(&mut s.panes.projects)
                        .folders
                        .watches
                        .insert(computer, Watching { number, task });
                }
                None => s
                    .panes
                    .projects
                    .folders
                    .owner
                    .watch_ended(&computer, false, now),
            },
            Demand::Read(job) => {
                match read_route(s, &job.computer) {
                    Some(to) => source::status(s, to, job),
                    None => s.panes.projects.folders.owner.job_read(
                        &job,
                        Answer::Lost(Lost::NotSent),
                        now,
                    ),
                }
            }
            Demand::Readback { job, read } => {
                // The page's own list is read again too, so the project
                // shows there.
                match &job.computer.pairing {
                    None => Shown::quiet(&mut s.data.projects).refresh_due = true,
                    Some(_) => crate::source::project_computers::refresh(s, &job.computer.machine),
                }
                let to = match &job.computer.pairing {
                    None => source::connected(s).then_some(To::Here),
                    Some(fingerprint) => {
                        destination(s, &job.computer.machine, fingerprint).map(To::Paired)
                    }
                };
                match to {
                    Some(to) => source::readback(s, to, job, read),
                    None => s.panes.projects.folders.owner.readback(&job, read, None),
                }
            }
        }
    }
    // A watch no job needs any more closes.
    let jobs = &Shown::peek(&s.panes.projects).folders;
    let done: Vec<Computer> = jobs
        .watches
        .keys()
        .filter(|computer| !jobs.owner.wants_watch(computer))
        .cloned()
        .collect();
    for computer in done {
        Shown::quiet(&mut s.panes.projects)
            .folders
            .watches
            .remove(&computer);
    }
    changed
}

/// The read the open form's GitHub choice needs on its own, once: the
/// accounts when it opens, then the first page of the account chosen.
fn vault_read(s: &mut App) -> bool {
    let Some(caller) = principal(s) else {
        return false;
    };
    let state = Shown::peek(&s.panes.projects);
    let Some(form) = state.form.as_ref() else {
        return false;
    };
    if form.new.draft.start() != StartWith::GithubRepository {
        return false;
    }
    // Tried on a copy first, so a poll with nothing to read writes nothing.
    let mut trial = form.new.draft.github.clone();
    if trial
        .next_read(&caller, &state.folders.owner.cooldowns)
        .is_none()
    {
        return false;
    }
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut() else {
        return false;
    };
    let Some(out) = form
        .new
        .draft
        .github
        .next_read(&caller, &state.folders.owner.cooldowns)
    else {
        return false;
    };
    source::vault(s, out);
    true
}

fn vault_answer(
    s: &mut App,
    ticket: alfonso_core::panes::projects::folders::vault::Ticket,
    answer: VaultAnswer,
    now: Instant,
) {
    let Some(caller) = principal(s) else {
        return;
    };
    let reviewed = s
        .panes
        .projects
        .form
        .as_ref()
        .map(|form| super::paired::reviewed(s, form));
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut() else {
        return;
    };
    let cooldowns = &mut state.folders.owner.cooldowns;
    let picker = &mut form.new.draft.github;
    let read = match answer {
        VaultAnswer::Repositories(read) => {
            picker.answer_repositories(ticket, read, &caller, cooldowns, now);
            return;
        }
        VaultAnswer::Accounts(read) => read,
    };
    if !picker.rechecking() {
        picker.answer_accounts(ticket, read, &caller, cooldowns, now);
        return;
    }
    let review = form.review;
    match picker.answer_recheck(ticket, read.clone(), review, &caller, cooldowns, now) {
        Rechecked::Ignored => {
            picker.answer_accounts(ticket, read, &caller, cooldowns, now);
        }
        Rechecked::Changed | Rechecked::Refused => form.new.waiting = None,
        Rechecked::Send(source) => {
            let Some(waiting) = form.new.waiting.take() else {
                return;
            };
            // The form the Add was pressed on, unchanged since, and the
            // very source it reviewed.
            if waiting.review != review
                || reviewed != Some(form.reviewed)
                || *waiting.attempt.source() != source
            {
                return;
            }
            if !clone_blocked(s, waiting.attempt.principal(), waiting.attempt.source()) {
                dispatch(s, waiting.attempt, waiting.to);
            }
        }
    }
}

/// Starts the job `attempt` reviewed, over `to`, once.
fn dispatch(s: &mut App, attempt: Attempt, to: To) -> bool {
    let computer = attempt.computer().clone();
    let key = attempt.key().to_owned();
    let Ok(request) = s.panes.projects.folders.owner.dispatch(attempt) else {
        return false;
    };
    if let Some(form) = s.panes.projects.form.as_mut() {
        form.new.sent = Some(key.clone());
        form.new.note = None;
        form.new.failure_project = None;
        form.new.check_clone_access = false;
        form.new.clone_failure = None;
    }
    source::add(s, to, computer, key, request);
    true
}

/// The gate's operation for an Add: the start of exactly this job, with
/// every argument and its key, on the computer and link it goes to.
fn add_operation(attempt: &Attempt, to: &To) -> Operation {
    let request = attempt.request().request();
    let operation = Operation {
        kind: Op::ProjectFolderAdd.name(),
        target: attempt.workspace_id().to_owned(),
        choice: String::from_utf8(request.body()).expect("JSON is UTF-8"),
    };
    on_route(operation, attempt.computer(), to)
}

/// `operation` on the paired computer and link `to` names: the same press
/// on another link is another operation.
fn on_route(operation: Operation, computer: &Computer, to: &To) -> Operation {
    match (to, &computer.pairing) {
        (To::Paired(to), Some(fingerprint)) => WritePlace::Paired {
            fingerprint: fingerprint.clone(),
            number: to.binding.number,
        }
        .operation(None, operation),
        _ => operation,
    }
}

/// The open form in `pane` of the window `tx` runs in, while it still
/// shows the change numbered `review`, uncovered.
fn drawn<'a>(s: &'a App, pane: u64, review: u64, tx: &Tx) -> Option<&'a Form> {
    let window = s.windows.id_of(tx.window_key());
    s.panes
        .projects
        .form_in(window, pane)
        .filter(|form| form.review == review && super::paired::shown_uncovered(s, window, pane))
}

/// Add pressed on a form whose folder the computer makes. Nothing is held
/// before the press, so a form closed before it sends nothing. A GitHub
/// repository is read again from the vault first, and the job starts only
/// if that read still lists it, with nothing changed since the press.
pub(super) fn submit(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(form) = drawn(s, pane, review, tx) else {
        return;
    };
    // A change no poll has numbered yet counts too.
    if form.reviewed != super::paired::reviewed(s, form) || form.new.waiting.is_some() {
        return;
    }
    let Some(principal) = principal(s) else {
        return;
    };
    let Some((workspace, _)) = workspace(form) else {
        return;
    };
    let computer = computer(form);
    if (computer.pairing.is_some() && !may_pair(&principal))
        || s.panes
            .projects
            .folders
            .owner
            .view(&principal, &computer.machine, workspace)
            .is_some()
    {
        return;
    }
    let Ok(source) = form.new.draft.source() else {
        return;
    };
    if clone_blocked(s, &principal, &source) {
        return;
    }
    match root::first(form.new.draft.start(), root(s, form)) {
        First::Job => {}
        First::Refresh => {
            if form.new.parent.is_none() {
                refresh_root(s);
            }
            return;
        }
        First::Form | First::Held => return,
    }
    let Some(to) = write_route(s, &computer) else {
        return;
    };
    let key = outbox::new_id();
    let name = form.new.draft.name().text().to_owned();
    let github = matches!(
        source,
        alfonso_core::panes::projects::folders::NewSource::Github { .. }
    );
    let Some(attempt) = Attempt::new(&principal, computer, workspace, &name, source, &key) else {
        return;
    };
    if !s.allows("Projects & Workspaces", &add_operation(&attempt, &to), tx) {
        return;
    }
    if !github {
        dispatch(s, attempt, to);
        return;
    }
    let now = crate::gate::now(s);
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut() else {
        return;
    };
    let Some(out) =
        form.new
            .draft
            .github
            .recheck(review, &principal, &mut state.folders.owner.cooldowns, now)
    else {
        return;
    };
    form.new.waiting = Some(Waiting {
        attempt,
        review,
        to,
    });
    source::vault(s, out);
}

/// The job or unanswered Add the open form shows, with who it is for.
fn shown_job<'a>(s: &'a App, form: &Form) -> Option<(String, View<'a>)> {
    let principal = principal(s)?;
    let (workspace, _) = workspace(form)?;
    let machine = form.picked().map_or("", |picked| picked.machine.as_str());
    let view = s
        .panes
        .projects
        .folders
        .owner
        .view(&principal, machine, workspace)?;
    Some((principal, view))
}

/// The computer whose job, or Add whose answer never came, is held for
/// `workspace` when it is a paired one the place can still tell apart:
/// the Add project entry opens the form there, which shows it. `None` for
/// this computer, where every form opens anyway.
pub(super) fn held_place(s: &App, workspace: &str) -> Option<super::paired::Place> {
    let principal = principal(s)?;
    let owner = &s.panes.projects.folders.owner;
    if owner.view(&principal, "", workspace).is_some() {
        return None;
    }
    let known = Known::new(s);
    known.candidates().iter().find_map(|candidate| {
        let view = owner.view(&principal, candidate.machine, workspace)?;
        let reach = super::paired::reach(s, &known, candidate.machine)?;
        (view.attempt.computer().pairing.as_deref() == Some(reach.fingerprint.as_str())).then(
            || {
                super::paired::Place::Paired(Picked {
                    machine: candidate.machine.to_owned(),
                    fingerprint: reach.fingerprint.clone(),
                    link: reach.binding.as_ref().map(|binding| binding.number),
                    label: reach.label.clone(),
                })
            },
        )
    })
}

/// Whether the form shows a job, or an Add whose answer never came, in
/// place of its fields.
pub(super) fn shows_job(s: &App, form: &Form) -> bool {
    shown_job(s, form).is_some()
}

/// The job the open form shows, as its presses name it.
fn job_ref(s: &App, form: &Form) -> Option<JobRef> {
    let principal = principal(s)?;
    let (workspace, _) = workspace(form)?;
    s.panes
        .projects
        .folders
        .owner
        .job_ref(&principal, &computer(form).machine, workspace)
}

/// Try again on an Add whose answer never came: the very same request,
/// with its key, for the same person, computer and pairing.
pub(super) fn try_again(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(form) = drawn(s, pane, review, tx) else {
        return;
    };
    let Some((principal, view)) = shown_job(s, form) else {
        return;
    };
    if !matches!(view.shown, Stage::Unresolved { retrying: false })
        || clone_blocked(s, &principal, view.attempt.source())
    {
        return;
    }
    let attempt = view.attempt.clone();
    let computer = computer(form);
    let Some(to) = write_route(s, &computer) else {
        return;
    };
    if !s.allows("Projects & Workspaces", &add_operation(&attempt, &to), tx) {
        return;
    }
    let Some(request) =
        s.panes
            .projects
            .folders
            .owner
            .try_again(&principal, &computer, attempt.workspace_id())
    else {
        return;
    };
    source::add(s, to, computer, attempt.key().to_owned(), request);
}

/// Check again under a job: its status read once more after a lost
/// cancel, or the project list after a list read that didn't show the
/// project. Never a cancel or an Add.
pub(super) fn check_job(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(form) = drawn(s, pane, review, tx) else {
        return;
    };
    let (Some(principal), Some(job)) = (principal(s), job_ref(s, form)) else {
        return;
    };
    if s.panes.projects.folders.owner.check_again(&principal, &job) {
        s.wake_for_poll();
    }
}

/// View project on a job done, once the refreshed list shows the project
/// it added: the form closes and the project opens in its place.
pub(super) fn view_project(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(form) = drawn(s, pane, review, tx) else {
        return;
    };
    let Some((principal, view)) = shown_job(s, form) else {
        return;
    };
    let Stage::Job(job) = view.shown else {
        return;
    };
    let Some(project) = job.project.map(str::to_owned) else {
        return;
    };
    let Some(job) = job_ref(s, form) else {
        return;
    };
    let state = &mut *s.panes.projects;
    state.folders.owner.dismiss(&principal, &job);
    state.form = None;
    show_pick(s, Pick::Project(project), true, pane, tx);
}

/// Back to form on a job cancelled: the form shows again, as it was.
pub(super) fn back_to_form(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    let Some(form) = drawn(s, pane, review, tx) else {
        return;
    };
    let (Some(principal), Some(job)) = (principal(s), job_ref(s, form)) else {
        return;
    };
    if s.panes.projects.folders.owner.dismiss(&principal, &job) {
        super::paired::touch(&mut s.panes.projects);
        crate::ui::focus_when_shown(tx, Action::StartMenu.id());
    }
}

/// Check again on the GitHub choice: only the read that failed or waited,
/// once, and never before GitHub's wait has passed.
pub(super) fn check_vault(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    if drawn(s, pane, review, tx).is_some() {
        read_vault_again(s);
    }
}

pub(super) fn failure_project<'a>(s: &App, form: &'a Form) -> Option<&'a str> {
    let id = form.new.failure_project.as_deref()?;
    s.data.projects.registry.as_ref()?.project(id)?;
    Some(id)
}

pub(super) fn open_failure_project(s: &mut App, pane: u64, review: u64, tx: &mut Tx) {
    if let Some(id) = drawn(s, pane, review, tx)
        .and_then(|form| failure_project(s, form))
        .map(str::to_owned)
    {
        show_pick(s, Pick::Project(id), true, pane, tx);
    }
}

/// GitHub was connected: the open form reads its accounts again by itself.
/// Nothing typed in it changes.
pub(crate) fn github_connected(s: &mut App) {
    let waits = Shown::peek(&s.panes.projects)
        .form
        .as_ref()
        .is_some_and(|form| form.new.draft.start() == StartWith::GithubRepository);
    if waits {
        read_vault_again(s);
    }
}

fn read_vault_again(s: &mut App) {
    let Some(caller) = principal(s) else {
        return;
    };
    let now = crate::gate::now(s);
    let state = &mut *s.panes.projects;
    let Some(form) = state.form.as_mut() else {
        return;
    };
    let cooldowns = &mut state.folders.owner.cooldowns;
    let picker = &mut form.new.draft.github;
    let out = if form.new.check_clone_access {
        let out = picker.check_clone_access(&caller, cooldowns, now);
        if out.is_some() {
            form.new.check_clone_access = false;
            form.new.note = None;
        }
        out
    } else {
        picker.check_again(&caller, cooldowns, now)
    };
    if let Some(out) = out {
        source::vault(s, out);
    }
}

/// Choose… for the workspace's folder when a new folder has none to go
/// in: this computer's picker, whose press authorizes setting that one
/// workspace's folder, or the paired computer's folder browser.
pub(super) fn choose_root(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if !form
        .new
        .parent
        .as_ref()
        .is_some_and(|parent| matches!(parent.step(), Step::Choosing | Step::Review { .. }))
        || s.windows.get(window).gate.looks_only()
        || s.panes.projects.prompted_write_pending()
    {
        return;
    }
    if form.picked().is_some() {
        super::browse::open_for_form(s, pane, true, tx);
        return;
    }
    let Some((workspace, _)) = workspace(form) else {
        return;
    };
    let (workspace, number) = (workspace.to_owned(), form.number);
    if !source::connected(s) {
        return;
    }
    let control = Action::ChooseWorkspaceRoot.id();
    let Some(token) = s.allows_pick(&control, Op::ProjectSetWorkspaceRoot.name(), &workspace, tx)
    else {
        return;
    };
    let target = Target::WorkspaceFolder(workspace);
    super::actions::clear_folder_picker_problem(s, &target);
    tx.open_folder(
        FileDialogOptions {
            title: "Choose a workspace folder".into(),
            ..Default::default()
        },
        move |s: &mut App, result, _| {
            let result = super::actions::picked_path(result);
            if !s.windows.has(window) {
                return;
            }
            let path = if visible(s, window) == Some(pane)
                && s.panes.projects.form_in(window, pane).is_some_and(|form| {
                    form.number == number
                        && form.picked().is_none()
                        && form.new.parent.as_ref().is_some_and(|parent| {
                            matches!(parent.step(), Step::Choosing | Step::Review { .. })
                        })
                }) {
                match result {
                    Ok(path) => path,
                    Err(words) => {
                        super::actions::folder_picker_problem(s, target, words);
                        None
                    }
                }
            } else {
                None
            };
            let Some(path) = path else {
                s.windows.get_mut(window).gate.cancel_pick(token);
                return;
            };
            // The picker's answer is this change's review, as the
            // workspace's own Choose a folder… takes it: the folder is read
            // a last time, and set only if the workspace still has none.
            let state = &mut *s.panes.projects;
            state.serial += 1;
            let read = state.serial;
            let form = state.form.as_mut().expect("checked the form");
            let parent = form.new.parent.as_mut().expect("checked the parent");
            parent.chose(path);
            let then = parent.confirm(read);
            form.new.pick = Some((window, token));
            follow_parent(s, then);
        },
    );
}

/// The Start with menu.
pub(super) fn start_menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if !editable(s, form) {
        return;
    }
    let number = form.number;
    let offered = makes_offered(s, form);
    let present = form.new.draft.start();
    let choices = alfonso_core::panes::projects::folders::start_choices(
        alfonso_core::panes::projects::folders::Form::ExistingWorkspace,
    );
    let items = choices
        .iter()
        .map(|&start| {
            let mut item = menu::Item::action(start.label(), move |s, tx| {
                choose_start(s, number, start, tx);
            });
            item.disabled = start.makes_folder() && !offered;
            item
        })
        .collect();
    let separators = choices
        .iter()
        .position(|start| start.after_rule())
        .into_iter()
        .collect();
    let icons = choices
        .iter()
        .enumerate()
        .map(|(at, &start)| (at, draw::start_icon(start)))
        .collect();
    in_column(
        menu::Opened::new(Action::StartMenu.id(), "Start with", items),
        form,
    )
    .checked(choices.iter().position(|&start| start == present))
    .separators(separators)
    .icons(icons)
    .highlight_checked()
    .show(s, tx);
}

/// A menu opened from a choice in the form's value column: under the choice's
/// left edge, as wide as the column, up to the menu's widest bound.
fn in_column(menu: menu::Opened, form: &Form) -> menu::Opened {
    let menu = menu.align_start();
    if form.new.column > 0. {
        let width = form.new.column.min(draw::MENU_WIDEST);
        menu.chooser(width)
    } else {
        menu
    }
}

/// Opens again, at the column's width, the menu of a choice in the form
/// open in `pane` that was opened before the form's value column was
/// first laid out, as a picture opens one.
fn refit_menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(menu) = s.windows.get(tx.window_key()).menu.as_ref() else {
        return;
    };
    let open: fn(&mut App, u64, &mut Tx) = if menu.anchored_to(&Action::StartMenu.id()) {
        start_menu
    } else if menu.anchored_to(&Action::AccountMenu.id()) {
        account_menu
    } else if menu.anchored_to(&Action::RepositoryMenu.id()) {
        repository_menu
    } else {
        return;
    };
    open(s, pane, tx);
}

/// The person picked `start` in the Start with of the form numbered
/// `number`.
fn choose_start(s: &mut App, number: u64, start: StartWith, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s
        .panes
        .projects
        .form
        .as_ref()
        .filter(|form| form.number == number && form.window == window)
    else {
        return;
    };
    if !editable(s, form) || (start.makes_folder() && !makes_offered(s, form)) {
        return;
    }
    let form = s.panes.projects.form.as_mut().expect("checked the form");
    form.new.draft.set_start(start);
    form.new.waiting = None;
    follow_name(&mut form.new);
    // No folder makes the project without a folder, as the new workspace
    // form's "This project has no folder" tick does: it drops the folder
    // chosen, and whether that folder held a Git repository, which picked
    // the project's kind.
    form.no_folder = start == StartWith::NoFolder;
    if form.no_folder {
        form.project_folder = None;
        form.git = None;
    }
    super::forms::changed(s);
    s.wake_for_poll();
}

/// The Name field shows the name the draft holds, once a suggestion
/// changed it.
fn follow_name(new: &mut New) {
    if new.draft.name().text() != new.name.text {
        new.name = TextEdit::new(new.draft.name().text());
    }
}

/// Whether the form's fields take a change now.
pub(super) fn editable(s: &App, form: &Form) -> bool {
    !form.settled(s)
        && form.new.waiting.is_none()
        && form
            .new
            .parent
            .as_ref()
            .is_none_or(|parent| matches!(parent.step(), Step::Back))
        && shown_job(s, form).is_none()
}

/// The person typed in the Name or Address field of a new folder.
pub(super) fn edited(s: &mut App, address: bool) {
    let Some(form) = s.panes.projects.form.as_mut() else {
        return;
    };
    let new = &mut form.new;
    if address {
        new.draft.edit_address(new.address.text.clone());
        follow_name(new);
    } else {
        new.draft.edit_name(new.name.text.clone());
    }
    new.note = None;
    new.failure_project = None;
    new.check_clone_access = false;
    new.clone_failure = None;
    super::paired::touch(&mut s.panes.projects);
}

/// The GitHub App menu: the accounts the last read listed, each with its
/// kind, or that it can't read files.
pub(super) fn account_menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if !editable(s, form) {
        return;
    }
    let number = form.number;
    let picker = &form.new.draft.github;
    let accounts = picker.accounts();
    let checked = picker
        .account()
        .filter(|row| row.contents_read)
        .and_then(|chosen| accounts.iter().position(|row| row == chosen));
    let warnings = accounts
        .iter()
        .enumerate()
        .filter_map(|(at, row)| (!row.contents_read).then_some(at))
        .collect();
    // Each account's kind, or that it can't read files, at the row's end.
    let ends = accounts
        .iter()
        .enumerate()
        .map(|(at, row)| {
            (
                at,
                alfonso_core::panes::projects::folders::vault::account_detail(row).to_owned(),
            )
        })
        .collect();
    let items = accounts
        .iter()
        .map(|row| {
            let id = row.installation_id;
            menu::Item::action(row.account_login.clone(), move |s, tx| {
                pick_github(s, number, tx, |draft| draft.choose_account(id));
            })
        })
        .collect();
    let menu = menu::Opened::new(Action::AccountMenu.id(), "GitHub App", items).align_start();
    let menu = if form.new.column > 0. {
        menu.fit_chooser(form.new.column)
    } else {
        menu
    };
    menu.checked(checked)
        .ends(ends)
        .warnings(warnings)
        .highlight_checked()
        .show(s, tx);
}

/// The Repository menu: every page read so far, each with whether it is
/// private, and More repositories… while there is a further page.
pub(super) fn repository_menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if !editable(s, form) {
        return;
    }
    let number = form.number;
    let picker = &form.new.draft.github;
    let rows = picker.repositories();
    let checked = picker
        .repository()
        .and_then(|chosen| rows.iter().position(|row| row.full_name == chosen));
    // Whether each repository is private, at the row's end.
    let ends = rows
        .iter()
        .enumerate()
        .map(|(at, row)| {
            (
                at,
                alfonso_core::panes::projects::folders::vault::visibility(row).to_owned(),
            )
        })
        .collect();
    let mut items: Vec<menu::Item> = rows
        .iter()
        .map(|row| {
            let name = row.full_name.clone();
            menu::Item::action(row.full_name.clone(), move |s, tx| {
                pick_github(s, number, tx, |draft| draft.choose_repository(&name));
            })
        })
        .collect();
    if picker.more_offered() {
        items.push(menu::Item::action(
            alfonso_core::panes::projects::folders::vault::MORE,
            move |s, tx| more_repositories(s, number, tx),
        ));
    }
    in_column(
        menu::Opened::new(Action::RepositoryMenu.id(), "Repository", items),
        form,
    )
    .checked(checked)
    .ends(ends)
    .highlight_checked()
    .show(s, tx);
}

/// A pick in a GitHub menu of the form numbered `number`.
fn pick_github(s: &mut App, number: u64, tx: &mut Tx, pick: impl FnOnce(&mut Draft) -> bool) {
    let window = s.windows.id_of(tx.window_key());
    if !s
        .panes
        .projects
        .form
        .as_ref()
        .is_some_and(|form| form.number == number && form.window == window && editable(s, form))
    {
        return;
    }
    let state = &mut *s.panes.projects;
    let form = state.form.as_mut().expect("checked the form");
    if pick(&mut form.new.draft) {
        follow_name(&mut form.new);
        super::paired::touch(state);
        s.wake_for_poll();
    }
}

/// More repositories…: the chosen account's next page, once.
fn more_repositories(s: &mut App, number: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(caller) = principal(s) else {
        return;
    };
    if !s
        .panes
        .projects
        .form
        .as_ref()
        .is_some_and(|form| form.number == number && form.window == window && editable(s, form))
    {
        return;
    }
    let now = crate::gate::now(s);
    let state = &mut *s.panes.projects;
    let form = state.form.as_mut().expect("checked the form");
    let out = form
        .new
        .draft
        .github
        .more(&caller, &mut state.folders.owner.cooldowns, now);
    if let Some(out) = out {
        source::vault(s, out);
    }
}

/// Cancel clone, held on a job's progress: the job, the person who started
/// it, and where the hold's control stands. The hold acts only while all
/// of it still stands as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderCancel {
    job: JobRef,
    window: WindowId,
    pane: u64,
    /// The link a paired computer's cancel was drawn for.
    link: Option<u64>,
}

impl FolderCancel {
    /// Whether the cancel still stands as drawn in `pane` of the window
    /// `which`: the form there shows this job, for the person signed in,
    /// the job can be cancelled, and its computer still offers the cancel
    /// on the same link.
    pub(crate) fn offered(&self, s: &App, which: impl Which, pane: u64) -> bool {
        let window = s.windows.id_of(which);
        window == self.window
            && pane == self.pane
            && super::paired::shown_uncovered(s, window, pane)
            && s.panes.projects.form_in(window, pane).is_some_and(|form| {
                job_ref(s, form).as_ref() == Some(&self.job)
                    && shown_job(s, form).is_some_and(
                        |(_, view)| matches!(view.shown, Stage::Job(job) if job.can_cancel),
                    )
            })
            && principal(s).as_deref() == Some(self.job.principal.as_str())
            && match write_route(s, &self.job.computer) {
                Some(To::Here) => self.link.is_none(),
                Some(To::Paired(to)) => self.link == Some(to.binding.number),
                None => false,
            }
    }

    pub(crate) fn hold_key(&self) -> String {
        format!(
            "projects-folder-cancel:{}:{}",
            self.job.computer.machine, self.job.job_id
        )
    }

    pub(crate) fn operation(&self) -> Operation {
        let operation = Operation {
            kind: Op::ProjectFolderCancel.name(),
            target: self.job.job_id.clone(),
            choice: self.job.computer.machine.clone(),
        };
        match (&self.job.computer.pairing, self.link) {
            (Some(fingerprint), Some(number)) => WritePlace::Paired {
                fingerprint: fingerprint.clone(),
                number,
            }
            .operation(None, operation),
            _ => operation,
        }
    }

    pub(crate) fn button(&self, _pane: u64) -> String {
        CANCEL_CLONE.into()
    }
}

/// The key of the Cancel clone control.
pub(super) const CANCEL_CLONE: &str = "projects-button-cancel-clone";

/// The Cancel clone the form open in `pane` of `window` would hold now.
pub(super) fn folder_cancel(s: &App, window: WindowId, pane: u64) -> Option<FolderCancel> {
    let form = s.panes.projects.form_in(window, pane)?;
    let job = job_ref(s, form)?;
    let link = match write_route(s, &job.computer)? {
        To::Here => None,
        To::Paired(to) => Some(to.binding.number),
    };
    let cancel = FolderCancel {
        job,
        window,
        pane,
        link,
    };
    cancel.offered(s, window, pane).then_some(cancel)
}

/// The hold on Cancel clone ran its course in the window `which`: the
/// cancel goes once, if all it was held for still stands.
pub(crate) fn send_folder_cancel(s: &mut App, target: FolderCancel, which: impl Which) {
    if !target.offered(s, which, target.pane) {
        return;
    }
    let Some(to) = write_route(s, &target.job.computer) else {
        return;
    };
    if s.panes
        .projects
        .folders
        .owner
        .cancel(&target.job.principal, &target.job, true)
        .is_some()
    {
        source::cancel(s, to, target.job);
    }
}

/// The form's controls for a new folder, in the order Tab reaches them,
/// after the Computer choice.
pub(super) fn controls(s: &App, form: &Form, keys: &mut Vec<(String, Option<Action>)>) {
    let entry = |action: Action| (action.id(), Some(action));
    if let Some((_, view)) = shown_job(s, form) {
        job::controls(s, form, &view, keys);
        return;
    }
    let editable = editable(s, form);
    if editable {
        keys.push(entry(Action::StartMenu));
    }
    draw::controls(s, form, editable, keys);
}

/// Before the step numbered `step` of the paired change sent as `attempt`
/// leaves: when it sets the workspace folder the open Project form asked
/// for, the paired computer's list is read afresh first, and `answer` is
/// kept here until that read completes; only an explicit null in the read
/// lets the change go. Then this returns `None`. Any other change is
/// answered as before: `answer` is handed back to the caller.
pub(super) fn last_check(
    s: &mut App,
    attempt: u64,
    step: usize,
    answer: tokio::sync::oneshot::Sender<bool>,
) -> Option<tokio::sync::oneshot::Sender<bool>> {
    let state = &s.panes.projects;
    let Some(out) = state
        .paired_out
        .as_ref()
        .filter(|out| out.attempt == attempt)
    else {
        return Some(answer);
    };
    let Target::PairedWorkspaceFolder(machine, id) = &out.target else {
        return Some(answer);
    };
    // A review the workspace's own row opened goes as it always has.
    let Some(number) = super::paired_folders::asked_by(s, out.window, out.pane, &out.target) else {
        return Some(answer);
    };
    // One a form asked for goes only while that form still asks for it.
    let Some(form) = state.form.as_ref().filter(|form| form.number == number) else {
        let _ = answer.send(false);
        return None;
    };
    let asked = (out.window, out.pane) == (form.window, form.pane)
        && form
            .picked()
            .is_some_and(|picked| picked.machine == *machine)
        && workspace(form).is_some_and(|(workspace, _)| workspace == id)
        && form
            .new
            .parent
            .as_ref()
            .is_some_and(|parent| matches!(parent.step(), Step::Review { .. }));
    if !asked {
        let _ = answer.send(false);
        return None;
    }
    let review = super::paired_folders::under_form_number(s, form);
    let to =
        destination(s, &out.machine, &out.fingerprint).filter(|to| to.binding.number == out.link);
    let (Some(review), Some(to)) = (review, to) else {
        let _ = answer.send(false);
        return None;
    };
    let state = &mut *s.panes.projects;
    state.serial += 1;
    let number = state.serial;
    let form = state.form.as_mut().expect("checked the form");
    form.new.last_check = Some(LastCheck {
        number,
        attempt,
        step,
        review,
        answer,
    });
    source::root_read(s, to, number);
    None
}

/// The last read of the paired computer's list, numbered `number`, came
/// back with `listing`: the held change leaves only while that read gives
/// the workspace an explicit null, the press is still within the gate's
/// expiry, and its review, pairing, link and form all still stand.
fn last_read(s: &mut App, number: u64, listing: Option<&alfonso_core::wire::projects::Listing>) {
    let Some(form) = s.panes.projects.form.as_mut() else {
        return;
    };
    let Some(check) = form.new.last_check.take_if(|check| check.number == number) else {
        return;
    };
    let form = s.panes.projects.form.as_ref().expect("checked the form");
    let null = workspace(form).is_some_and(|(workspace, _)| {
        listing.map(|listing| Root::in_listing(listing, workspace)) == Some(Root::Missing)
    });
    let review = super::paired_folders::under_form_number(s, form) == Some(check.review);
    let current = s
        .panes
        .projects
        .paired_out
        .as_ref()
        .filter(|out| out.attempt == check.attempt)
        .filter(|out| {
            crate::gate::now(s).saturating_duration_since(out.pressed) <= alfonso_core::gate::EXPIRY
        })
        .and_then(|out| destination(s, &out.machine, &out.fingerprint).map(|to| (out, to)))
        .is_some_and(|(out, to)| to.binding.number == out.link);
    let may = null && review && current && super::paired::may_send(s, check.attempt, check.step);
    // Not set: the change ends unsent, and the page's list read after it
    // shows the folder the computer holds now.
    let _ = check.answer.send(may);
}

/// A paired computer's review of the workspace folder a Project form asked
/// for goes with that form, unless its change is on its way: it was made
/// for the form's new project, never for the workspace's own row.
fn drop_left_review(s: &mut App) -> bool {
    let Some(number) = super::paired_folders::open_for_form(s) else {
        return false;
    };
    let state = &s.panes.projects;
    let asking =
        state.form.as_ref().is_some_and(|form| {
            form.number == number
                && form.new.parent.as_ref().is_some_and(|parent| {
                    matches!(parent.step(), Step::Choosing | Step::Review { .. })
                })
        });
    if asking || state.paired_out.is_some() {
        return false;
    }
    s.panes.projects.folder_review = None;
    true
}
