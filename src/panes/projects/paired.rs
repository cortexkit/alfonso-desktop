//! A Projects form's Computer choice, and adding a project or a workspace on
//! a paired computer from it: what the form shows and allows for the
//! computer picked, the change its Add sends there, step by step, and what
//! the form, or the line above the pane, says of how it went. Core's
//! `panes::projects::paired` holds the rules and the words; this file
//! feeds them what the app holds and keeps the form's state.
//!
//! A form on this computer works as it always has; this file only adds the
//! choice above its fields. A paired computer is named and reached by its
//! machine id and the one pairing that id has; its label is the one every
//! part of the place uses. Nothing here reads from a draw: picking a computer
//! makes the poll want its list of projects, and the source reads it.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::projects::paired::{self as said, Change, Entry, Link};
use alfonso_core::panes::projects::placement::{new_project_id_on, new_workspace_id_on};
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::{Binding, LinkAnswer};
use alfonso_core::wire::conn::CancelWrite;
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::{Listing, NewProject, NewWorkspace, PairedStop, Pending};
use rune::{El, Tx, col, row};

use super::computers::{Known, words};
use super::draw::{Tone, button, line};
use super::forms::FIELD_SIZE;
use super::*;
use crate::menu;
use crate::shown::Shown;
use crate::source::project_computers::{self as computers_source, offer_now};
use crate::source::projects::paired::{self as source, Destination};
use crate::source::reach::WritePlace;
use crate::ui::REGULAR;
use crate::ui::scale::{BODY, META, S6, S10, S12, TEXT};

/// Where a form adds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Place {
    #[default]
    Here,
    Paired(Picked),
}

/// A paired computer picked in a form: by its machine id, with the pairing
/// and link it was picked on, which a path chosen on it belongs to, and the
/// label it went by then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Picked {
    pub(super) machine: String,
    pub(super) fingerprint: String,
    pub(super) link: Option<u64>,
    pub(super) label: String,
}

/// A paired change some step of which was confirmed, or whose add went
/// unanswered. Its remaining steps keep their bodies and keys: Try again
/// sends exactly them, on the same pairing, and nothing else ever does.
pub(super) struct Plan {
    pub(super) machine: String,
    pub(super) fingerprint: String,
    pub(super) pending: Pending,
    /// What the confirmed steps did, as said before the problem.
    prefix: Option<String>,
    /// The words for a step whose answer never came, kept when the plan
    /// ends for good.
    uncertain: Option<String>,
    /// The add itself went unanswered: a later list must not show the
    /// project with other details than reviewed.
    unanswered_add: bool,
    /// The number of the last list read sent when the outcome came: only a
    /// list read after it shows what the change did.
    after: u64,
    /// The plan can't go on: only Cancel is left.
    pub(super) ended: bool,
}

/// The change on its way to a paired computer.
pub(super) struct Out {
    pub(super) attempt: u64,
    /// A delayed read on the other computer must not extend the press.
    pub(super) pressed: std::time::Instant,
    pub(super) target: Target,
    pub(super) window: WindowId,
    pub(super) pane: u64,
    pub(super) machine: String,
    pub(super) fingerprint: String,
    pub(super) link: u64,
    pub(super) cancel: Arc<CancelWrite>,
}

/// What a paired computer made from a form, said above the pane's cards
/// and detail in the window the form was open in.
pub(super) struct Made {
    pub(super) window: WindowId,
    pub(super) pane: u64,
    pub(super) words: String,
    pub(super) hire: Option<AddedProject>,
}

/// A project confirmed by Add, with the computer that confirmed it. The
/// notice can open it before any other computer has learned its details.
pub(super) struct AddedProject {
    pub(super) attempt: u64,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) fingerprint: String,
    pub(super) computer: String,
}

/// The key of the line above the pane that says what a paired computer
/// made.
pub(super) const MADE: &str = "projects-made";

/// What the foot of a form adding on the paired computer labelled
/// `computer` says before anything is sent: where the change goes and that
/// it is confirmed here. A request asks the computer to approve a folder
/// and never approves it, so nothing here says it does. None once a step
/// went: the feedback under the buttons says what was done and what is
/// left.
pub(super) fn form_note(form: &Form, computer: &str) -> Option<String> {
    if form
        .plan
        .as_ref()
        .is_some_and(|plan| plan.pending.confirmed() > 0)
    {
        return None;
    }
    Some(match (&form.kind, form.no_folder) {
        (FormKind::Workspace, no_folder) => {
            let note = format!(
                "Add the project on {computer}, then create its workspace. This computer asks you to verify it\u{2019}s you for each change."
            );
            if no_folder {
                format!(
                    "{note} {}",
                    alfonso_core::panes::projects::no_folder::FORM_NOTE
                )
            } else {
                note
            }
        }
        (FormKind::Project { .. }, true) => {
            format!("Add this project on {computer}. You can’t give it a folder later.")
        }
        (FormKind::Project { .. }, false) => {
            format!(
                "Verify it\u{2019}s you here to add the project on {computer} and request folder approval."
            )
        }
    })
}

/// The Add button of a form adding on a paired computer, which asks for a
/// confirmation here before anything is sent.
pub(super) fn add_button(workspace: bool) -> &'static str {
    if workspace {
        "Add workspace…"
    } else {
        "Add project…"
    }
}

impl Form {
    /// Whether the form's Computer choice can no longer change: a step of
    /// its change was confirmed, on this computer or a paired one, or a
    /// change is on its way.
    pub(super) fn settled(&self, s: &App) -> bool {
        self.partly_added || self.plan.is_some() || s.panes.projects.sending.is_some()
    }

    /// The paired computer the form adds to, if it adds to one.
    pub(super) fn picked(&self) -> Option<&Picked> {
        match &self.place {
            Place::Paired(picked) => Some(picked),
            Place::Here => None,
        }
    }

    fn workspace_form(&self) -> bool {
        matches!(self.kind, FormKind::Workspace)
    }

    /// The change the form makes, by the names typed or shown.
    fn change(&self) -> Change<'_> {
        let project = self.project_name.text.trim();
        match &self.kind {
            FormKind::Project { .. } => Change::Project { project },
            FormKind::Workspace => Change::Workspace {
                workspace: self.workspace_name.text.trim(),
                project,
            },
        }
    }

    /// Clears what was chosen on another computer: both folders and the
    /// name a folder suggested, but never a name the person typed.
    fn clear_paths(&mut self) {
        self.project_folder = None;
        self.workspace_folder = None;
        self.git = None;
        self.chosen_on = None;
        if self
            .suggested
            .take()
            .is_some_and(|suggested| suggested == self.project_name.text)
        {
            self.project_name = TextEdit::default();
        }
    }

    /// Everything that decides what Add or Try again would send, and on
    /// which computer, pairing and link, as a hash.
    fn reviewed_now(&self) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.window.hash(&mut hash);
        self.number.hash(&mut hash);
        self.place.hash(&mut hash);
        self.workspace_name.text.hash(&mut hash);
        self.project_name.text.hash(&mut hash);
        self.workspace_folder.hash(&mut hash);
        self.project_folder.hash(&mut hash);
        self.no_folder.hash(&mut hash);
        self.project_kind.hash(&mut hash);
        self.git.hash(&mut hash);
        self.partly_added.hash(&mut hash);
        self.plan
            .as_ref()
            .map(|plan| (plan.pending.confirmed(), plan.ended, plan.after))
            .hash(&mut hash);
        hash.finish()
    }
}

/// The form's change moved on: its buttons are drawn anew under another
/// key, and a press drawn before counts for nothing.
pub(super) fn touch(state: &mut State) {
    state.reviews += 1;
    let review = state.reviews;
    if let Some(form) = state.form.as_mut() {
        form.review = review;
    }
}

/// What decides the open form's change now, as a hash: its own fields,
/// and for a paired computer the pairing, link and offers it would go
/// over.
pub(super) fn reviewed(s: &App, form: &Form) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    form.reviewed_now().hash(&mut hash);
    super::folders::reviewed(s, form, &mut hash);
    if let Some(picked) = form.picked() {
        let known = Known::new(s);
        if let Some(reach) = reach(s, &known, &picked.machine) {
            reach.fingerprint.hash(&mut hash);
            if let Some(binding) = reach.binding.as_ref() {
                binding.number.hash(&mut hash);
                Shown::peek(&s.data.details_actions)
                    .offers
                    .receipt(&reach.fingerprint, binding)
                    .hash(&mut hash);
            }
        }
    }
    hash.finish()
}

/// Numbers the change the open form shows anew when something that
/// decides it changed, even with no press saying so: a pairing, a link,
/// the offers, a kept change's progress. True when it did.
pub(super) fn keep_review(s: &mut App) -> bool {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return false;
    };
    let now = reviewed(s, form);
    if now == form.reviewed {
        return false;
    }
    touch(&mut s.panes.projects);
    s.panes
        .projects
        .form
        .as_mut()
        .expect("checked the form")
        .reviewed = now;
    true
}

/// Whether pane `pane` of the window `which` shows the place, with no
/// dialog over it: only there does a press of its controls count.
pub(super) fn shown_uncovered(s: &App, which: WindowId, pane: u64) -> bool {
    s.windows.has(which) && visible(s, which) == Some(pane) && s.windows.get(which).dialog.is_none()
}

/// The Try again under the form's outcome `target`, drawn for the change
/// the form shows now.
pub(super) fn retry_action(form: &Form, target: Target) -> Action {
    match target {
        target @ Target::PairedForm(..) => Action::RetryPaired {
            target,
            review: form.review,
        },
        target => Action::Retry(target),
    }
}

/// A paired computer as the place can reach it now: its link, offers and
/// label.
pub(super) struct Reach {
    pub(super) fingerprint: String,
    pub(super) label: String,
    pub(super) link: LinkAnswer,
    pub(super) binding: Option<Binding>,
}

/// The paired computer with machine id `machine`, while the place can tell
/// it apart.
pub(super) fn reach(s: &App, known: &Known<'_>, machine: &str) -> Option<Reach> {
    let candidate = known.candidate(machine)?;
    Some(Reach {
        fingerprint: candidate.fingerprint.to_owned(),
        label: known.peer(machine).unwrap_or_default().to_owned(),
        link: s.data.links.link_for(candidate.fingerprint),
        binding: s.data.computer_bindings.get(candidate.fingerprint).cloned(),
    })
}

/// Whether the paired computer `fingerprint` shares `op` now.
fn offer(s: &App, fingerprint: &str, op: Op) -> Offer {
    offer_now(&s.data, fingerprint, op)
}

/// What the Computer choice says of the paired computer `reach`, in the
/// New workspace form when `workspace`; none for one with no link.
fn entry(s: &App, reach: &Reach, workspace: bool) -> Option<Entry> {
    let link = match reach.link {
        LinkAnswer::NoLink => Link::None,
        LinkAnswer::NotYet => Link::NotYet,
        LinkAnswer::Ready(_) if reach.binding.is_none() => Link::NotYet,
        LinkAnswer::Ready(_) => Link::Ready,
    };
    Entry::of(link, |op| offer(s, &reach.fingerprint, op), workspace)
}

/// One line of the Computer choice.
struct Choice {
    place: Place,
    words: String,
    enabled: bool,
}

/// The paired lines of the Computer choice, in the inventory's order.
fn paired_choices(s: &App, known: &Known<'_>, workspace: bool) -> Vec<Choice> {
    let mut lines = Vec::new();
    for candidate in known.candidates() {
        let Some(reach) = reach(s, known, candidate.machine) else {
            continue;
        };
        let Some(entry) = entry(s, &reach, workspace) else {
            continue;
        };
        let place = Place::Paired(Picked {
            machine: candidate.machine.to_owned(),
            fingerprint: reach.fingerprint.clone(),
            link: reach.binding.as_ref().map(|binding| binding.number),
            label: reach.label.clone(),
        });
        lines.push(Choice {
            place,
            words: entry.words(&reach.label),
            enabled: entry == Entry::Ready,
        });
    }
    lines
}

/// The paired computers the form would let the person pick now.
pub(super) fn available(s: &App, workspace: bool) -> Vec<Picked> {
    let known = Known::new(s);
    if !shows_choice(&known) {
        return Vec::new();
    }
    paired_choices(s, &known, workspace)
        .into_iter()
        .filter_map(|line| match line.place {
            Place::Paired(picked) if line.enabled => Some(picked),
            _ => None,
        })
        .collect()
}

/// The form's Computer choice, including the last label for a place it
/// picked but no longer lists.
fn choices(s: &App, known: &Known<'_>, form: &Form) -> Vec<Choice> {
    let mut lines = vec![Choice {
        place: Place::Here,
        words: known.here().to_owned(),
        enabled: true,
    }];
    lines.extend(paired_choices(s, known, form.workspace_form()));
    if let Some(picked) = form
        .picked()
        .filter(|_| picked_line(&lines, form).is_none())
    {
        lines.push(Choice {
            place: form.place.clone(),
            words: said::unavailable(&picked.label),
            enabled: false,
        });
    }
    lines
}

/// The line of `lines` that stands for what `form` has picked.
fn picked_line(lines: &[Choice], form: &Form) -> Option<usize> {
    lines
        .iter()
        .position(|line| match (&line.place, &form.place) {
            (Place::Here, Place::Here) => true,
            (Place::Paired(line), Place::Paired(picked)) => line.machine == picked.machine,
            _ => false,
        })
}

/// Whether the form shows a Computer choice: once a directory read named
/// this computer, which a paired computer is told apart from.
pub(super) fn shows_choice(known: &Known<'_>) -> bool {
    known.identified()
}

/// The form's Computer choice, with what it says of the computer picked
/// under it; none before this computer is identified, when the form adds
/// here alone.
pub(super) fn field(s: &InWindow, pane: u64, form: &Form) -> Option<El> {
    let known = Known::new(s);
    if !shows_choice(&known) {
        return None;
    }
    let p = &s.palette;
    let lines = choices(s, &known, form);
    let shown = picked_line(&lines, form)
        .and_then(|at| lines.get(at))
        .map_or_else(|| known.here().to_owned(), |line| line.words.clone());
    let action = Action::ComputerMenu;
    let key = action.id();
    let value = if form.settled(s) {
        words(shown, BODY, p.ink).px(S10).py(S6)
    } else {
        let open = s
            .window()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&key));
        crate::ui::picker::button(
            s,
            key,
            &shown,
            Some(crate::ui::picker::Lead::Mark(&crate::icons::MONITOR)),
            format!("{}: {shown}", said::COMPUTER),
            open,
            move |s: &mut App, tx| actions::activate(s, action.clone(), pane, tx),
        )
    };
    let (label_width, indent) = super::forms::track(form);
    let note = |said: String| {
        words(said, META, p.ink_3)
            .pl(indent)
            .min_w(0.)
            .wrap_anywhere()
    };
    let status = form
        .picked()
        .and_then(|picked| match listing(s, form, picked) {
            Listed::Reading => Some(said::READING_FOLDERS.to_owned()),
            Listed::Missing => Some(said::workspace_missing(&picked.label)),
            Listed::Ready(_) => None,
        });
    let add_workspace = missing_workspace_action(s, form).zip(form.picked());
    Some(
        col()
            .key("projects-form-computer")
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S12)
                    .center_y()
                    .child(line(said::COMPUTER, FIELD_SIZE, REGULAR, p.ink_3).w(label_width))
                    .child(row().grow(1.).min_w(0.).child(value)),
            )
            .children(status.filter(|_| form.plan.is_none()).map(note))
            .children(add_workspace.map(|(action, picked)| {
                row().w_full().min_w(0.).pl(indent).child(button(
                    s,
                    pane,
                    &said::add_missing_workspace(&picked.label),
                    action,
                    Tone::Quiet,
                    true,
                ))
            })),
    )
}

pub(super) fn missing_workspace_action(s: &App, form: &Form) -> Option<Action> {
    let picked = form.picked()?;
    if form.settled(s) || !matches!(listing(s, form, picked), Listed::Missing) {
        return None;
    }
    let reach = reach(s, &Known::new(s), &picked.machine)?;
    (reach.fingerprint == picked.fingerprint
        && reach.binding.as_ref().map(|binding| binding.number) == picked.link
        && entry(s, &reach, true) == Some(Entry::Ready))
    .then_some(Action::AddMissingWorkspace(form.number))
}

/// Keeps the draft on the same computer, but makes its workspace rather
/// than asking that computer to put the project in one it doesn't have.
pub(super) fn add_missing_workspace(s: &mut App, pane: u64, number: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !shown_uncovered(s, window, pane) {
        return;
    }
    let Some(form) = s
        .panes
        .projects
        .form_in(window, pane)
        .filter(|form| form.number == number && missing_workspace_action(s, form).is_some())
    else {
        return;
    };
    let FormKind::Project { name, .. } = &form.kind else {
        return;
    };
    let name = TextEdit::new(name);
    let target = form.target();
    let state = &mut *s.panes.projects;
    let form = state.form.as_mut().expect("checked the form");
    form.kind = FormKind::Workspace;
    form.workspace_name = name;
    state.feedback.remove(&target);
    touch(state);
    crate::ui::focus_when_shown(tx, super::forms::WORKSPACE_NAME);
    s.wake_for_poll();
}

/// The Computer choice's menu, for the form open in `pane` of the window
/// `tx` runs in.
pub(super) fn menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) = s.panes.projects.form_in(window, pane) else {
        return;
    };
    if form.settled(s) {
        return;
    }
    let known = Known::new(s);
    if !shows_choice(&known) {
        return;
    }
    let number = form.number;
    let lines = choices(s, &known, form);
    let checked = picked_line(&lines, form);
    let items = lines
        .into_iter()
        .map(|line| {
            let place = line.place;
            let mut item = menu::Item::action(line.words, move |s, tx| {
                pick(s, number, place, tx);
            });
            item.disabled = !line.enabled;
            item
        })
        .collect();
    menu::Opened::new(Action::ComputerMenu.id(), said::COMPUTER, items)
        .checked(checked)
        .show(s, tx);
}

/// The person picked `place` in the Computer choice of the form numbered
/// `number`. A computer that can't be picked now, or a form whose change
/// already went in part, changes nothing. Picking another computer clears
/// the folders chosen and the name they suggested, never a typed name.
fn pick(s: &mut App, number: u64, place: Place, tx: &mut Tx) {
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
    if form.settled(s) {
        return;
    }
    let place = match place {
        Place::Here => Place::Here,
        Place::Paired(picked) => {
            let known = Known::new(s);
            let Some(reach) = reach(s, &known, &picked.machine) else {
                return;
            };
            if entry(s, &reach, form.workspace_form()) != Some(Entry::Ready) {
                return;
            }
            Place::Paired(Picked {
                machine: picked.machine,
                fingerprint: reach.fingerprint,
                link: reach.binding.as_ref().map(|binding| binding.number),
                label: reach.label,
            })
        }
    };
    let same = match (&form.place, &place) {
        (Place::Here, Place::Here) => true,
        (Place::Paired(was), Place::Paired(now)) => was.machine == now.machine,
        _ => false,
    };
    if same {
        return;
    }
    let target = Target::Form(number);
    let state = &mut *s.panes.projects;
    let form = state.form.as_mut().expect("checked the form");
    form.clear_paths();
    form.new.computer_changed();
    form.place = place;
    let paired = form
        .picked()
        .map(|picked| Target::PairedForm(picked.machine.clone(), number));
    state.feedback.remove(&target);
    if let Some(paired) = paired {
        state.feedback.remove(&paired);
    }
    touch(state);
    s.wake_for_poll();
}

/// What the picked computer's list of projects says for `form`.
pub(super) enum Listed<'a> {
    /// Not read since it was picked, or not current.
    Reading,
    /// It doesn't hold the workspace the new project goes in.
    Missing,
    Ready(&'a Listing),
}

pub(super) fn listing<'a>(s: &'a App, form: &Form, picked: &Picked) -> Listed<'a> {
    let Some(listing) = s.data.project_computers.current(&picked.machine) else {
        return Listed::Reading;
    };
    match &form.kind {
        FormKind::Project { workspace, .. } if !holds_workspace(listing, workspace) => {
            Listed::Missing
        }
        _ => Listed::Ready(listing),
    }
}

pub(super) fn holds_workspace(listing: &Listing, workspace: &str) -> bool {
    listing
        .workspaces
        .iter()
        .flatten()
        .any(|row| row.workspace_id.as_deref() == Some(workspace))
}

/// Whether the form's Choose… for its workspace's folder (`workspace`) or
/// its project's can open now, and the line that says why not where one
/// does. On this computer it always can, as it always could.
pub(super) fn chooser(s: &App, form: &Form, workspace: bool) -> (bool, Option<&'static str>) {
    let Some(picked) = form.picked() else {
        return (true, None);
    };
    let known = Known::new(s);
    let Some(reach) = reach(s, &known, &picked.machine) else {
        return (false, None);
    };
    if reach.fingerprint != picked.fingerprint
        || entry(s, &reach, form.workspace_form()) != Some(Entry::Ready)
        || !matches!(listing(s, form, picked), Listed::Ready(_))
    {
        return (false, None);
    }
    if workspace && offer(s, &reach.fingerprint, Op::ProjectSetWorkspaceRoot) != Offer::Shared {
        return (false, Some(said::NO_WORKSPACE_FOLDER));
    }
    if offer(s, &reach.fingerprint, Op::CoreFolderBrowse) != Offer::Shared {
        return (false, Some(said::NO_BROWSING));
    }
    (true, None)
}

/// Whether the form's Add may send its change to the paired computer
/// `picked`: the computer can still be picked, its list was read since and
/// holds the workspace the project goes in, and it shares every step the
/// change takes.
pub(super) fn ready(s: &App, form: &Form, picked: &Picked) -> bool {
    let known = Known::new(s);
    let Some(reach) = reach(s, &known, &picked.machine) else {
        return false;
    };
    if reach.fingerprint != picked.fingerprint
        || entry(s, &reach, form.workspace_form()) != Some(Entry::Ready)
        || !matches!(listing(s, form, picked), Listed::Ready(_))
    {
        return false;
    }
    if form.workspace_folder.is_some()
        && offer(s, &reach.fingerprint, Op::ProjectSetWorkspaceRoot) != Offer::Shared
    {
        return false;
    }
    match form.kind {
        FormKind::Project { .. } => true,
        FormKind::Workspace => (1..=80).contains(&form.workspace_name.text.trim().chars().count()),
    }
}

/// A paired change about to be sent.
pub(super) struct Start {
    pub(super) target: Target,
    pub(super) window: WindowId,
    pub(super) pane: u64,
    pub(super) machine: String,
    pub(super) fingerprint: String,
    pub(super) binding: Binding,
    pub(super) pending: Pending,
}

/// Sends the change `start` describes, on the press `tx` handles, once the
/// input gate lets that press do exactly this change on that computer's
/// link: every step still to send, in order, with its arguments. Nothing
/// is sent unless the computer shares every one of those steps now, and
/// its list of projects. True when it went.
pub(super) fn start(s: &mut App, tx: &mut Tx, start: Start) -> bool {
    if s.panes.projects.sending.is_some() {
        return false;
    }
    let remaining = start.pending.ops()[start.pending.confirmed()..].to_vec();
    let needed = std::iter::once(Op::ProjectsEnumerate).chain(remaining);
    if needed
        .into_iter()
        .any(|op| offer(s, &start.fingerprint, op) != Offer::Shared)
    {
        return false;
    }
    let Some(catalog) = Shown::peek(&s.data.details_actions)
        .offers
        .catalog(&start.fingerprint, &start.binding)
        .cloned()
    else {
        return false;
    };
    let Some(operation) = start.pending.operation() else {
        return false;
    };
    let place = WritePlace::Paired {
        fingerprint: start.fingerprint.clone(),
        number: start.binding.number,
    };
    let operation = place.operation(None, operation);
    let pressed = crate::gate::now(s);
    if !s.allows("Projects & Workspaces", &operation, tx) {
        return false;
    }
    let state = &mut *s.panes.projects;
    state.attempts += 1;
    let attempt = state.attempts;
    let cancel = Arc::new(CancelWrite::default());
    state.feedback.remove(&start.target);
    state.sending = Some(start.target.clone());
    state.paired_out = Some(Out {
        attempt,
        pressed,
        target: start.target,
        window: start.window,
        pane: start.pane,
        machine: start.machine,
        fingerprint: start.fingerprint,
        link: start.binding.number,
        cancel: cancel.clone(),
    });
    let to = Destination {
        binding: start.binding,
        catalog,
    };
    source::send(s, attempt, to, start.pending, cancel);
    true
}

/// Add pressed in the form open in `pane` of the window `tx` runs in, on a
/// paired computer: a new project's and workspace's ids are none that
/// computer's current list, this computer's list or the directory last
/// read name.
pub(super) fn submit(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(form) =
        s.panes.projects.form_in(window, pane).filter(|form| {
            form.plan.is_none() && form.reviewed == reviewed(s, form) && form.ready(s)
        })
    else {
        return;
    };
    let Some(picked) = form.picked() else {
        return;
    };
    let known = Known::new(s);
    let Some((fingerprint, Some(binding))) =
        reach(s, &known, &picked.machine).map(|reach| (reach.fingerprint, reach.binding))
    else {
        return;
    };
    let Listed::Ready(chosen) = listing(s, form, picked) else {
        return;
    };
    let here = s.data.projects.registry.as_ref();
    let directory = Shown::peek(&s.data.project_computers).directory();
    let name = form.project_name.text.trim();
    // A form ready to send has a folder, or makes a project with none.
    let folder = form.project_folder.as_deref().filter(|_| !form.no_folder);
    let Some(id) = new_project_id_on(
        chosen,
        here,
        directory,
        name,
        &actions::id_part(form.number),
    ) else {
        return;
    };
    let key = outbox::new_id();
    let project = NewProject {
        id: &id,
        name,
        folder,
        key: &key,
    };
    // A paired computer's project gets its kind there, after it is made:
    // no kind is sent with it.
    let pending = match &form.kind {
        FormKind::Project { workspace, .. } => Pending::add_project(project, workspace, None),
        FormKind::Workspace => {
            let workspace_name = form.workspace_name.text.trim();
            let Some(workspace) = new_workspace_id_on(
                chosen,
                here,
                directory,
                workspace_name,
                &actions::id_part(form.number),
            ) else {
                return;
            };
            let folder_key = outbox::new_id();
            Pending::add_workspace(
                project,
                NewWorkspace {
                    id: &workspace,
                    name: workspace_name,
                    key: &outbox::new_id(),
                    folder: form
                        .workspace_folder
                        .as_deref()
                        .map(|path| (path, folder_key.as_str())),
                },
            )
        }
    };
    let machine = picked.machine.clone();
    let target = Target::PairedForm(machine.clone(), form.number);
    start(
        s,
        tx,
        Start {
            target,
            window,
            pane,
            machine,
            fingerprint,
            binding,
            pending,
        },
    );
}

/// Whether the step at `step` of the change sent as `attempt` may leave
/// now: the form or review it was pressed in still stands, on the same
/// pairing and link, and the list it was reviewed against still holds what
/// it needs. A change whose form or review is gone is cancelled, so its
/// outcome says nothing.
pub(super) fn may_send(s: &App, attempt: u64, step: usize) -> bool {
    let Some(out) = s
        .panes
        .projects
        .paired_out
        .as_ref()
        .filter(|out| out.attempt == attempt)
    else {
        return false;
    };
    if let Target::PairedApproval(folder) = &out.target {
        return super::paired_approval::may_send(s, out, folder);
    }
    let owner = s.windows.has(out.window)
        && match &out.target {
            Target::PairedForm(machine, number) => s
                .panes
                .projects
                .form_in(out.window, out.pane)
                .is_some_and(|form| {
                    form.number == *number
                        && form
                            .picked()
                            .is_some_and(|picked| picked.machine == *machine)
                }),
            Target::PairedWorkspaceFolder(..) => {
                super::paired_folders::review_stands(s, out.window, out.pane, &out.target)
            }
            _ => false,
        };
    if !owner {
        out.cancel.cancel();
        alfonso_core::log_line!("projects: a paired change lost its form before step {step}");
        return false;
    }
    let known = Known::new(s);
    let same = reach(s, &known, &out.machine).is_some_and(|reach| {
        reach.fingerprint == out.fingerprint
            && reach.binding.as_ref().map(|binding| binding.number) == Some(out.link)
    });
    same && match &out.target {
        Target::PairedForm(..) => s
            .panes
            .projects
            .form_in(out.window, out.pane)
            .and_then(|form| Some(listing(s, form, form.picked()?)))
            .is_some_and(|listed| matches!(listed, Listed::Ready(_))),
        _ => super::paired_folders::source_holds(s, &out.target),
    }
}

/// What a form's change on a paired computer came to.
enum Then {
    /// It was all made: the form closes, and the pane says so.
    Made(String),
    /// Nothing was made, and the form stays as it was.
    Editable(String),
    /// Part of it may have been made: the rest is kept for Try again.
    Kept {
        problem: String,
        uncertain: Option<String>,
        unanswered_add: bool,
    },
    Nothing,
}

/// How the change sent as `attempt` ended, as `pending` and `result` came
/// back. Only its own form or review hears of it, and only while it still
/// stands; the computer's list is read again while some demand holds it.
pub(super) fn written(
    s: &mut App,
    attempt: u64,
    pending: Pending,
    result: Result<(), PairedStop>,
    tx: &mut Tx,
) {
    let Some(out) = s
        .panes
        .projects
        .paired_out
        .take_if(|out| out.attempt == attempt)
    else {
        return;
    };
    if s.panes.projects.sending.as_ref() == Some(&out.target) {
        s.panes.projects.sending = None;
    }
    let after = Shown::peek(&s.data.project_computers).last_read();
    computers_source::refresh(s, &out.machine);
    match &out.target {
        Target::PairedForm(_, number) => {
            form_written(s, &out, *number, pending, result, after, tx);
        }
        Target::PairedWorkspaceFolder(..) => {
            super::paired_folders::written(s, &out, &pending, &result);
        }
        Target::PairedApproval(folder) => super::paired_approval::written(s, &out, folder, &result),
        _ => {}
    }
}

/// The label the computer `machine` goes by now, or else the one it was
/// picked under.
fn label_of(s: &App, machine: &str, picked: Option<&Picked>) -> String {
    let known = Known::new(s);
    known
        .peer(machine)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .or_else(|| picked.map(|picked| picked.label.clone()))
        .unwrap_or_default()
}

fn joined(parts: &[Option<&str>]) -> String {
    parts
        .iter()
        .flatten()
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

fn form_written(
    s: &mut App,
    out: &Out,
    number: u64,
    pending: Pending,
    result: Result<(), PairedStop>,
    after: u64,
    tx: &mut Tx,
) {
    let Some(form) = s
        .panes
        .projects
        .form_in(out.window, out.pane)
        .filter(|form| form.number == number)
    else {
        return;
    };
    let label = label_of(s, &out.machine, form.picked());
    let change = form.change();
    let ops = pending.ops();
    let confirmed = &ops[..pending.confirmed()];
    let step = pending.next_op().unwrap_or(Op::ProjectRegister);
    let prefix = change.prefix(confirmed, &label);
    let earlier = form.plan.as_ref();
    let unanswered_before = earlier.is_some_and(|plan| plan.unanswered_add);
    let then = match &result {
        Ok(()) => Then::Made(change.done(&label, said::awaits_approval(&pending))),
        Err(PairedStop::Cancelled) => Then::Nothing,
        Err(PairedStop::Unsent) if prefix.is_none() && !unanswered_before => {
            Then::Editable(said::unsent(&label))
        }
        Err(PairedStop::Unsent) => Then::Kept {
            problem: said::unsent(&label),
            uncertain: earlier.and_then(|plan| plan.uncertain.clone()),
            unanswered_add: unanswered_before,
        },
        // A first step refused outright made nothing.
        Err(PairedStop::Refused(refusal)) if prefix.is_none() => {
            Then::Editable(change.refused(step, &label, refusal))
        }
        Err(PairedStop::Refused(refusal)) => Then::Kept {
            problem: change.refused(step, &label, refusal),
            uncertain: None,
            unanswered_add: false,
        },
        Err(PairedStop::Failed(_)) => {
            let problem = change.uncertain(step, &label);
            Then::Kept {
                uncertain: Some(problem.clone()),
                problem,
                unanswered_add: step == Op::ProjectRegister,
            }
        }
    };
    let target = out.target.clone();
    let state = &mut *s.panes.projects;
    match then {
        Then::Nothing => {}
        Then::Made(said) => {
            state.feedback.remove(&target);
            state.form = None;
            state.made = Some(Made {
                window: out.window,
                pane: out.pane,
                words: said,
                hire: pending
                    .registered()
                    .filter(|_| !said::project_awaits_approval(&pending))
                    .map(|project| AddedProject {
                        attempt: out.attempt,
                        id: project.project_id.clone(),
                        name: project.name.clone(),
                        fingerprint: out.fingerprint.clone(),
                        computer: label,
                    }),
            });
            if s.windows.id(tx.window_key()) == Some(out.window) {
                crate::ui::focus(tx, pane_key(out.pane));
            }
        }
        Then::Editable(said) => {
            let form = state.form.as_mut().expect("checked the form");
            form.plan = None;
            state.feedback.insert(
                target,
                Feedback {
                    detail_agent: None,
                    words: said,
                    retry: None,
                    cannot_ask_first: None,
                },
            );
        }
        Then::Kept {
            problem,
            uncertain,
            unanswered_add,
        } => {
            // An earlier answer that never came is still said beside the
            // problem that stopped this attempt.
            let earlier = uncertain.as_deref().filter(|earlier| *earlier != problem);
            let said = joined(&[prefix.as_deref(), earlier, Some(&problem)]);
            let form = state.form.as_mut().expect("checked the form");
            form.plan = Some(Plan {
                machine: out.machine.clone(),
                fingerprint: out.fingerprint.clone(),
                pending: pending.clone(),
                prefix,
                uncertain,
                unanswered_add,
                after,
                ended: false,
            });
            state.feedback.insert(
                target,
                Feedback {
                    detail_agent: None,
                    words: said,
                    retry: Some(pending),
                    cannot_ask_first: None,
                },
            );
        }
    }
}

/// Whether Try again under `target` may send what is kept now: on the same
/// pairing, every remaining step and the list of projects still shared, a
/// list read since the outcome holding what the change needs, and, after
/// an add that went unanswered, showing the project as reviewed or not at
/// all. Any other target's Try again keeps its own rule.
pub(super) fn retry_allowed(s: &App, target: &Target) -> bool {
    let Target::PairedForm(machine, number) = target else {
        return true;
    };
    s.panes
        .projects
        .form
        .as_ref()
        .filter(|form| form.number == *number)
        .is_some_and(|form| retry_ready(s, form, machine))
}

fn retry_ready(s: &App, form: &Form, machine: &str) -> bool {
    let Some(plan) = form
        .plan
        .as_ref()
        .filter(|plan| !plan.ended && plan.machine == machine)
    else {
        return false;
    };
    if s.panes.projects.sending.is_some() {
        return false;
    }
    let known = Known::new(s);
    let Some(reach) = reach(s, &known, machine) else {
        return false;
    };
    if reach.fingerprint != plan.fingerprint || reach.binding.is_none() {
        return false;
    }
    let remaining = &plan.pending.ops()[plan.pending.confirmed()..];
    if std::iter::once(&Op::ProjectsEnumerate)
        .chain(remaining)
        .any(|op| offer(s, &plan.fingerprint, *op) != Offer::Shared)
    {
        return false;
    }
    let Some(listing) = s.data.project_computers.current_after(machine, plan.after) else {
        return false;
    };
    if let FormKind::Project { workspace, .. } = &form.kind
        && !holds_workspace(listing, workspace)
    {
        return false;
    }
    !(plan.unanswered_add && conflicts(listing, &plan.pending))
}

/// Whether `listing` shows the project `pending` adds with another name or
/// in another workspace than the add asked for.
fn conflicts(listing: &Listing, pending: &Pending) -> bool {
    let Some(params) = pending.params_of(Op::ProjectRegister) else {
        return false;
    };
    let Some(row) = params["projectId"]
        .as_str()
        .and_then(|id| listing.project(id))
    else {
        return false;
    };
    params["name"].as_str() != Some(row.name.as_str())
        || params["workspaceId"].as_str() != row.workspace_id.as_deref()
}

/// Try again pressed under `target` in `pane` of the window `tx` runs in,
/// as drawn for the form's change numbered `review`: the kept steps go
/// once more, with the same bodies and keys, on the pairing's current
/// link. A press drawn for another change, or in a window that no longer
/// shows the form uncovered, does nothing.
pub(super) fn retry(s: &mut App, target: Target, review: u64, pane: u64, tx: &mut Tx) {
    let Target::PairedForm(machine, number) = &target else {
        return;
    };
    let window = s.windows.id_of(tx.window_key());
    if !shown_uncovered(s, window, pane) {
        return;
    }
    let Some(form) = s.panes.projects.form_in(window, pane).filter(|form| {
        form.number == *number
            && form.review == review
            && form.reviewed == reviewed(s, form)
            && retry_ready(s, form, machine)
    }) else {
        return;
    };
    let plan = form.plan.as_ref().expect("checked the plan");
    let known = Known::new(s);
    let Some(binding) = reach(s, &known, machine).and_then(|reach| reach.binding) else {
        return;
    };
    let start_with = Start {
        target: target.clone(),
        window,
        pane,
        machine: machine.clone(),
        fingerprint: plan.fingerprint.clone(),
        binding,
        pending: plan.pending.clone(),
    };
    start(s, tx, start_with);
}

/// Keeps the open form's picked computer and its kept change in step with
/// the pairings and offers: a new pairing or link for the computer picked
/// clears the folders chosen on it, and a kept change whose pairing went,
/// or whose remaining steps the computer no longer shares, ends for good,
/// as one whose add went unanswered and whose list shows the project with
/// other details does. True when the form changed.
pub(super) fn settle(s: &mut App) -> bool {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return false;
    };
    let Some(picked) = form.picked() else {
        return false;
    };
    let known = Known::new(s);
    let now = reach(s, &known, &picked.machine);
    if form.plan.is_none() {
        let (fingerprint, link, label) = match &now {
            Some(reach) => (
                reach.fingerprint.clone(),
                reach.binding.as_ref().map(|binding| binding.number),
                Some(reach.label.clone()).filter(|label| !label.is_empty()),
            ),
            None => (picked.fingerprint.clone(), None, None),
        };
        let moved = fingerprint != picked.fingerprint || link != picked.link;
        let renamed = label.as_ref().is_some_and(|label| *label != picked.label);
        // Folders chosen over offers that no longer stand go, even when
        // the same link offers them again: they were chosen on what was
        // withdrawn.
        let lapsed = form.chosen_on.as_ref().is_some_and(|catalog| {
            let binding = s.data.computer_bindings.get(&picked.fingerprint);
            let mut needed = vec![
                Op::ProjectsEnumerate,
                Op::CoreFolderBrowse,
                Op::ProjectRegister,
            ];
            if form.workspace_form() {
                needed.push(Op::ProjectAssignWorkspace);
            }
            if form.workspace_folder.is_some() {
                needed.push(Op::ProjectSetWorkspaceRoot);
            }
            binding.is_none_or(|binding| {
                needed
                    .into_iter()
                    .any(|op| catalog.offer(binding, op) != Offer::Shared)
            })
        });
        if !moved && !renamed && !lapsed {
            return false;
        }
        let form = s.panes.projects.form.as_mut().expect("checked the form");
        if moved || lapsed {
            form.clear_paths();
        }
        if let Place::Paired(picked) = &mut form.place {
            picked.fingerprint = fingerprint;
            picked.link = link;
            if let Some(label) = label {
                picked.label = label;
            }
        }
        return true;
    }
    let plan = form.plan.as_ref().expect("checked the plan");
    if plan.ended {
        return false;
    }
    let label = label_of(s, &plan.machine, Some(picked));
    let replaced = now
        .as_ref()
        .is_none_or(|reach| reach.fingerprint != plan.fingerprint);
    let remaining = &plan.pending.ops()[plan.pending.confirmed()..];
    let withdrawn = !replaced
        && std::iter::once(&Op::ProjectsEnumerate)
            .chain(remaining)
            .any(|op| offer(s, &plan.fingerprint, *op) == Offer::Absent);
    let conflict = plan.unanswered_add
        && s.data
            .project_computers
            .current_after(&plan.machine, plan.after)
            .is_some_and(|listing| conflicts(listing, &plan.pending));
    let tail = if replaced || withdrawn {
        said::cannot_continue(&label)
    } else if conflict {
        said::different_details(&label)
    } else {
        return false;
    };
    let said = if conflict && !(replaced || withdrawn) {
        let kept = s
            .panes
            .projects
            .feedback
            .get(&Target::PairedForm(plan.machine.clone(), form.number))
            .map(|feedback| feedback.words.clone())
            .unwrap_or_default();
        joined(&[Some(&kept), Some(&tail)])
    } else {
        joined(&[
            plan.prefix.as_deref(),
            plan.uncertain.as_deref(),
            Some(&tail),
        ])
    };
    let target = Target::PairedForm(plan.machine.clone(), form.number);
    let state = &mut *s.panes.projects;
    let form = state.form.as_mut().expect("checked the form");
    if replaced || withdrawn {
        // What was chosen for the steps left goes with them.
        form.clear_paths();
    }
    form.plan.as_mut().expect("checked the plan").ended = true;
    state.feedback.insert(
        target,
        Feedback {
            detail_agent: None,
            words: said,
            retry: None,
            cannot_ask_first: None,
        },
    );
    true
}

/// The line above the pane `pane` in the window `which` saying what a
/// paired computer made from a form there; none elsewhere.
pub(super) fn made_line(s: &InWindow, pane: u64) -> Option<El> {
    let made = made_in(s, s.id(), pane)?;
    let p = &s.palette;
    Some(
        row()
            .key(MADE)
            .w_full()
            .min_w(0.)
            .px(card_rules::PAD)
            .pt(S10)
            .gap(S10)
            .center_y()
            .flex_wrap()
            .child(
                words(made.words.clone(), TEXT, p.ink_2)
                    .role("status")
                    .label(made.words.clone())
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere(),
            )
            .children(
                made_action(s, s.id(), pane)
                    .map(|action| button(s, pane, "Hire a Fonso…", action, Tone::Plain, true)),
            ),
    )
}

fn made_in(s: &App, window: WindowId, pane: u64) -> Option<&Made> {
    s.panes
        .projects
        .made
        .as_ref()
        .filter(|made| made.window == window && made.pane == pane)
}

pub(super) fn made_action(s: &App, window: WindowId, pane: u64) -> Option<Action> {
    let project = made_in(s, window, pane)?.hire.as_ref()?;
    Some(Action::HireAddedProject(project.attempt))
}

pub(super) fn hire_added(s: &mut App, pane: u64, attempt: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !shown_uncovered(s, window, pane) {
        return;
    }
    let Some(project) = made_in(s, window, pane)
        .and_then(|made| made.hire.as_ref())
        .filter(|project| project.attempt == attempt)
    else {
        return;
    };
    let (id, name, fingerprint, computer) = (
        project.id.clone(),
        project.name.clone(),
        project.fingerprint.clone(),
        project.computer.clone(),
    );
    crate::dialog::hire::open_added_project(s, &id, &name, &fingerprint, &computer, tx);
}

/// Drops the line above a pane once its window no longer shows the pane:
/// the person went elsewhere. True when it went.
pub(super) fn forget_made(s: &mut App) -> bool {
    let Some(made) = s.panes.projects.made.as_ref() else {
        return false;
    };
    if s.windows.has(made.window) && visible(s, made.window) == Some(made.pane) {
        return false;
    }
    s.panes.projects.made = None;
    true
}

/// Notes what the open form's Computer choice says now. Returns whether that
/// changed.
pub(super) fn follow_offers(s: &mut App) -> bool {
    let offered = choice_words(s);
    if Shown::peek(&s.panes.projects).offered == offered {
        return false;
    }
    s.panes.projects.offered = offered;
    true
}

/// The open form's Computer choice, each line's words and whether it can be
/// picked.
pub(super) fn choice_words(s: &App) -> Vec<(String, bool)> {
    let Some(form) = s.panes.projects.form.as_ref() else {
        return Vec::new();
    };
    let known = Known::new(s);
    choices(s, &known, form)
        .into_iter()
        .map(|line| (line.words, line.enabled))
        .collect()
}

/// The person picks this computer (`None`) or the paired computer
/// `machine` in the open form's Computer choice, for a test.
#[cfg(test)]
pub(super) fn pick_for_test(s: &mut App, machine: Option<&str>, tx: &mut Tx) {
    let Some(number) = s.panes.projects.form.as_ref().map(|form| form.number) else {
        return;
    };
    let place = match machine {
        None => Place::Here,
        Some(machine) => Place::Paired(Picked {
            machine: machine.to_owned(),
            fingerprint: String::new(),
            link: None,
            label: String::new(),
        }),
    };
    pick(s, number, place, tx);
}
