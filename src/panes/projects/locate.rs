//! A picker can return after the window, listing or computer changes.
//! It can open a review, but cannot spend a press on a directory change.

use super::{
    Action, App, Target, WindowId, actions, browse,
    computers::{Known, Row},
    paired::{self, Picked},
};
use crate::{
    shown::Shown,
    source::{
        project_computers,
        projects::{self as source, Link, locate::Route},
        reach::WritePlace,
    },
};
use alfonso_core::{
    panes::{
        details_dialog::remote_actions::{Approval, Offer},
        projects::locate::{Next, Step},
    },
    wire::{
        Op,
        bindings::LinkAnswer,
        conn::CancelWrite,
        projects::locate::{Answer, Block, Change, Source},
    },
};
use rune::{FileDialogOptions, Tx};
use std::{sync::Arc, time::Instant};

#[derive(Default)]
pub(super) struct State {
    picker: Option<Picker>,
    review: Option<Review>,
    pending: Option<Pending>,
}

impl State {
    pub(super) fn leave(&mut self, window: WindowId) {
        if self
            .picker
            .as_ref()
            .is_some_and(|p| p.owner.window == window)
        {
            self.picker = None;
        }
        if self
            .review
            .as_ref()
            .is_some_and(|r| r.owner.window == window)
        {
            self.review = None;
        }
    }

    // The native folder panel temporarily takes focus from the window. An
    // automatic list check at that point would discard its own selection.
    pub(super) fn choosing(&self) -> bool {
        self.picker.is_some() || self.review.as_ref().is_some_and(|r| r.step.choose())
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Entry {
    pub source: Source,
    pub computer: String,
    // A picture has a review to draw but no connection to send over.
    link: Option<Link>,
    list: u64,
    remote: Option<Peer>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Peer {
    picked: Picked,
    read: u64,
    offers: u64,
    pairing: String,
}

#[derive(Clone)]
struct Owner {
    window: WindowId,
    pane: u64,
    visit: u64,
    entry: Entry,
}

struct Picker {
    owner: Owner,
    number: u64,
    parent: Option<u64>,
}

pub(super) struct Review {
    owner: Owner,
    change: Change,
    pub number: u64,
    pub step: Step,
    pub checking: bool,
    // Paired list reads have their own serial, independent of local refreshes.
    after: u64,
}

struct Pending {
    owner: Owner,
    number: u64,
    pressed: Instant,
    cancel: Arc<CancelWrite>,
}

#[derive(Clone)]
pub(super) enum Press {
    Open(Box<Entry>),
    Refresh(Box<Entry>),
    Pick(u64),
    Back(u64),
    Next(u64, Next),
}

impl Press {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Open(entry) | Self::Refresh(entry) => {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut h = DefaultHasher::new();
                (entry.list, &entry.source, &entry.remote).hash(&mut h);
                let what = if matches!(self, Self::Open(_)) {
                    "open"
                } else {
                    "refresh"
                };
                format!("projects-locate-{what}-{:016x}", h.finish())
            }
            Self::Pick(n) => format!("projects-locate-pick-{n}"),
            Self::Back(n) => format!("projects-locate-back-{n}"),
            Self::Next(n, action) => format!("projects-locate-{action:?}-{n}"),
        }
    }
}

impl Entry {
    pub(super) fn actions(&self) -> [Action; 2] {
        let check = if self.remote.is_some() {
            Action::Locate(Press::Refresh(Box::new(self.clone())))
        } else {
            Action::CheckFolder(self.source.from.clone())
        };
        [check, Action::Locate(Press::Open(Box::new(self.clone())))]
    }

    pub(super) fn machine(&self) -> Option<&str> {
        self.remote.as_ref().map(|p| p.picked.machine.as_str())
    }

    fn current(&self, s: &App) -> bool {
        // A refresh with an unchanged reply does not invalidate the pane.
        // Its in-flight flags can veto a press but must not hide a button.
        let held = &s.data.projects;
        !held.refresh_due
            && !held.outdated
            && held.list_pending.is_none()
            && entry(s, &self.source.project, &self.source.from, self.machine()).as_ref()
                == Some(self)
    }

    fn refresh(&self, s: &mut App) {
        if let Some(machine) = self.machine() {
            project_computers::refresh(s, machine);
        } else {
            Shown::quiet(&mut s.data.projects).refresh_due = true;
            s.wake_for_poll();
        }
    }
}

pub(super) fn entry(s: &App, project: &str, path: &str, machine: Option<&str>) -> Option<Entry> {
    let held = &s.data.projects;
    if held.failed {
        return None;
    }
    let link = Link::current(s)?;
    let known = Known::new(s);
    let (remote, computer, listing) = match machine {
        None => {
            if !s.data.module_names.relocate_root() {
                return None;
            }
            (None, known.here().to_owned(), held.registry.as_ref()?)
        }
        Some(machine) => {
            let reach = paired::reach(s, &known, machine)?;
            let binding = reach.binding?;
            let fingerprint = &reach.fingerprint;
            if !matches!(reach.link, LinkAnswer::Ready(_))
                || reach.label.trim().is_empty()
                || s.data
                    .approval_keys
                    .details_readiness(fingerprint, Some(binding.number))
                    != Approval::Ready
                || [
                    Op::ProjectRelocateRoot,
                    Op::CoreFolderBrowse,
                    Op::ProjectsEnumerate,
                ]
                .into_iter()
                .any(|op| project_computers::offer_now(&s.data, fingerprint, op) != Offer::Shared)
            {
                return None;
            }
            let (read, listing) =
                s.data
                    .project_computers
                    .approval_listing(machine, fingerprint, &binding)?;
            let offers = s
                .data
                .details_actions
                .offers
                .receipt(fingerprint, &binding)?;
            let pairing = s.data.approval_keys.pairing_id(fingerprint)?.to_owned();
            let picked = Picked {
                machine: machine.into(),
                fingerprint: reach.fingerprint,
                link: Some(binding.number),
                label: reach.label.clone(),
            };
            (
                Some(Peer {
                    picked,
                    read,
                    offers,
                    pairing,
                }),
                reach.label,
                listing,
            )
        }
    };
    Some(Entry {
        source: Source::missing(listing, project, path)?,
        link: Some(link),
        list: held.lists,
        remote,
        computer,
    })
}

pub(super) fn peer_controls(s: &App, project: &str) -> Vec<Action> {
    let known = Known::new(s);
    let mut keys = Vec::new();
    for peer in known.project_rows(s, project) {
        if let Row::Folders {
            folders,
            stale: false,
        } = peer.row
        {
            for folder in folders {
                if folder.missing()
                    && let Some(missing) = entry(s, project, folder.path, Some(peer.machine))
                {
                    keys.extend(missing.actions());
                }
            }
        }
    }
    keys
}

impl Owner {
    fn selected(&self, s: &App) -> bool {
        s.windows.has(self.window)
            && self.visit == s.panes.projects.visit
            && actions::detail_project(s, self.window)
                .is_some_and(|(pane, id)| pane == self.pane && id == self.entry.source.project)
            && actions::bring_in(s, self.window, self.pane).is_none()
    }

    fn uncovered(&self, s: &App) -> bool {
        self.selected(s)
            && paired::shown_uncovered(s, self.window, self.pane)
            && s.windows.get(self.window).menu.is_none()
            && self.entry.current(s)
    }
}

impl Review {
    pub(super) fn entry(&self) -> &Entry {
        &self.owner.entry
    }
    pub(super) fn to(&self) -> &str {
        self.change.to()
    }
    pub(super) fn has_update(&self, s: &App) -> bool {
        // Settings’ update check only describes the computer running Alfonso.
        if self.checking || self.entry().machine().is_some() {
            return false;
        }
        let Some(id) = self.step.update_module() else {
            return false;
        };
        let Some(updates) = s.data.updates.as_ref() else {
            return false;
        };
        use alfonso_core::{module_names::plain, panes::settings::updates::Section};
        let Section::Known(computer) = &updates.facts.computer else {
            return false;
        };
        computer.pending.iter().any(|row| {
            (row.id == id || plain(id).is_some_and(|name| plain(&row.id) == Some(name)))
                && row
                    .from
                    .as_ref()
                    .is_none_or(|from| alfonso_core::versions::newer(&row.to, from))
        })
    }

    pub(super) fn controls(&self, s: &App) -> Vec<Action> {
        let mut keys = Vec::new();
        if self.step.choose() {
            keys.push(Action::Locate(Press::Pick(self.number)));
        }
        keys.push(Action::Locate(Press::Back(self.number)));
        if let Some(next) = self.step.next(self.has_update(s)) {
            keys.push(Action::Locate(Press::Next(self.number, next)));
        }
        keys
    }
}

pub(super) fn view(s: &App, which: WindowId, pane: u64) -> Option<&Review> {
    s.panes
        .projects
        .locate
        .review
        .as_ref()
        .filter(|r| r.owner.window == which && r.owner.pane == pane && r.owner.selected(s))
}

pub(super) fn activate(s: &mut App, pane: u64, press: Press, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || !paired::shown_uncovered(s, window, pane) {
        return;
    }
    let shown = view(s, window, pane);
    match press {
        Press::Open(entry) if shown.is_none() => {
            let owner = Owner {
                window,
                pane,
                entry: *entry,
                visit: s.panes.projects.visit,
            };
            choose(s, owner, None, tx);
        }
        Press::Pick(n) => {
            if let Some(r) = shown.filter(|r| r.number == n && r.step.choose() && !r.checking) {
                choose(s, r.owner.clone(), Some(n), tx);
            }
        }
        Press::Refresh(entry) if entry.current(s) => entry.refresh(s),
        Press::Back(n) if shown.is_some_and(|r| r.number == n) => {
            back(s, window, pane, tx);
        }
        Press::Next(n, next) => {
            let Some(r) = shown.filter(|r| {
                r.number == n && !r.checking && r.step.next(r.has_update(s)) == Some(next)
            }) else {
                return;
            };
            match next {
                Next::Check if r.step != Step::Unconfirmed => {
                    if !r.owner.uncovered(s) || s.windows.get(window).gate.looks_only() {
                        return;
                    }
                    let entry = r.owner.entry.clone();
                    s.panes.projects.locate.review.as_mut().unwrap().checking = true;
                    crate::ui::focus(tx, Press::Next(n, next).key());
                    entry.refresh(s);
                }
                Next::Check => r.owner.entry.clone().refresh(s),
                Next::Updates => crate::shell::open_updates(s, tx),
                Next::Approve | Next::Confirm | Next::Retry => send(s, window, pane, tx),
            }
        }
        _ => {}
    }
}

fn choose(s: &mut App, owner: Owner, parent: Option<u64>, tx: &mut Tx) {
    if !owner.uncovered(s)
        || s.panes.projects.prompted_write_pending()
        || s.windows.get(owner.window).gate.looks_only()
    {
        return;
    }
    let window = owner.window;
    let pane = owner.pane;
    let focus = parent.map_or_else(|| owner.entry.actions()[1].id(), |n| Press::Pick(n).key());
    let remote = owner.entry.remote.as_ref().map(|r| r.picked.clone());
    let name = alfonso_core::visible_text::confirmation(&owner.entry.source.name);
    let held = &mut *s.panes.projects;
    held.serial += 1;
    let number = held.serial;
    held.locate.picker = Some(Picker {
        owner,
        number,
        parent,
    });
    if let Some(remote) = remote {
        browse::open_for_move(s, pane, number, remote, &name, focus, tx);
    } else {
        tx.open_folder(
            FileDialogOptions {
                title: "Locate project folder".into(),
                ..Default::default()
            },
            move |s: &mut App, result, tx| {
                picked(
                    s,
                    window,
                    pane,
                    number,
                    actions::folder_dialog_path(result),
                    tx,
                );
            },
        );
    }
}

pub(super) fn waiting(s: &App, window: WindowId, pane: u64, number: u64) -> bool {
    let Some(p) = &s.panes.projects.locate.picker else {
        return false;
    };
    p.number == number
        && p.owner.window == window
        && p.owner.pane == pane
        && p.owner.selected(s)
        && p.owner.entry.current(s)
        && view(s, window, pane).map(|r| r.number) == p.parent
        && !s.panes.projects.prompted_write_pending()
}

pub(super) fn picked(
    s: &mut App,
    window: WindowId,
    pane: u64,
    number: u64,
    result: Result<Option<String>, &'static str>,
    tx: &mut Tx,
) {
    if !waiting(s, window, pane, number)
        || !paired::shown_uncovered(s, window, pane)
        || s.windows.id(tx.window_key()) != Some(window)
    {
        return;
    }
    let Some(picker) = s.panes.projects.locate.picker.take() else {
        return;
    };
    let owner = picker.owner;
    let problem = |s: &mut App, words: &str| {
        s.panes.projects.made = Some(paired::Made {
            window,
            pane,
            words: words.into(),
            hire: None,
        })
    };
    let path = match result {
        Ok(Some(path)) => path,
        Ok(None) => return,
        Err(words) => return problem(s, words),
    };
    let Some(change) = owner.entry.source.choose(path) else {
        return problem(s, "Choose a different location for this folder.");
    };
    // `waiting` checked this exact listing and connection. A local folder
    // with the same spelling says nothing about a paired computer's folder.
    let listing = match owner.entry.machine() {
        Some(machine) => s.data.project_computers.current(machine),
        None => s.data.projects.registry.as_ref(),
    };
    let Some(listing) = listing else { return };
    use alfonso_core::panes::projects::project_folder::{check_here, check_listed};
    let checked = if owner.entry.machine().is_some() {
        check_listed(change.to())
    } else {
        check_here(change.to())
    };
    let step = if checked.is_err() {
        Step::GitFolder
    } else {
        change.conflict(listing).map_or(Step::Review, Step::Blocked)
    };
    let state = &mut *s.panes.projects;
    state.made = None;
    state.locate.review = Some(Review {
        owner,
        change,
        number,
        step,
        checking: false,
        after: 0,
    });
    crate::ui::focus_when_shown(tx, Press::Back(number).key());
}

pub(super) fn back(s: &mut App, window: WindowId, pane: u64, tx: &mut Tx) -> bool {
    let Some(r) = view(s, window, pane) else {
        return false;
    };
    let focus = if r.entry().current(s) {
        r.entry().actions()[1].id()
    } else {
        super::pane_key(pane)
    };
    s.panes.projects.locate.review = None;
    crate::ui::focus_when_shown(tx, focus);
    true
}

fn send(s: &mut App, window: WindowId, pane: u64, tx: &Tx) {
    let Some(review) = view(s, window, pane) else {
        return;
    };
    if s.panes.projects.prompted_write_pending() || !review.owner.uncovered(s) {
        return;
    }
    let entry = review.entry();
    let mut operation = review.change.operation(review.number);
    let route = if let Some(remote) = &entry.remote {
        let fingerprint = &remote.picked.fingerprint;
        let Some(to) = source::paired::destination(s, fingerprint) else {
            return;
        };
        operation = WritePlace::Paired {
            fingerprint: fingerprint.clone(),
            number: to.binding.number,
        }
        .operation(None, operation);
        Route::Paired(to)
    } else {
        let Some(link) = entry.link.clone() else {
            return;
        };
        Route::Here(link)
    };
    let owner = review.owner.clone();
    let change = review.change.clone();
    if !s.allows("Projects & Workspaces", &operation, tx) {
        return;
    }
    let pressed = crate::gate::now(s);
    let held = &mut *s.panes.projects;
    held.serial += 1;
    let number = held.serial;
    let cancel = Arc::new(CancelWrite::default());
    held.sending = Some(Target::Locate);
    let review = held.locate.review.as_mut().expect("approved review");
    review.step = Step::Waiting;
    review.number = number;
    held.locate.pending = Some(Pending {
        owner,
        number,
        pressed,
        cancel: cancel.clone(),
    });
    source::locate::send(s, number, change, route, cancel);
}

pub(super) fn may_send(s: &App, number: u64) -> bool {
    let Some(out) = &s.panes.projects.locate.pending else {
        return false;
    };
    out.number == number
        && out.owner.uncovered(s)
        && !out.cancel.cancelled()
        && s.panes.projects.sending == Some(Target::Locate)
        && crate::gate::now(s).saturating_duration_since(out.pressed) <= alfonso_core::gate::EXPIRY
        && view(s, out.owner.window, out.owner.pane)
            .is_some_and(|r| r.number == number && r.step == Step::Waiting)
}

pub(super) fn answered(s: &mut App, number: u64, answer: Answer) {
    if s.panes
        .projects
        .locate
        .pending
        .as_ref()
        .is_none_or(|p| p.number != number)
    {
        return;
    }
    let after = s.data.project_computers.last_read();
    let state = &mut *s.panes.projects;
    let pending = state.locate.pending.take().expect("matched attempt");
    state.sending = None;
    let refresh = matches!(
        answer,
        Answer::Updated | Answer::Unknown | Answer::Blocked(Block::Stale | Block::NotSent)
    );
    if let Some(review) = state.locate.review.as_mut().filter(|r| r.number == number) {
        state.serial += 1;
        review.number = state.serial;
        review.after = after;
        review.step = match answer {
            Answer::Updated => Step::Updated,
            Answer::Blocked(block) => Step::Blocked(block),
            Answer::Confirm(reason, change) => {
                review.change = change;
                Step::Confirm(reason)
            }
            Answer::Unknown => Step::Unconfirmed,
        };
    }
    if refresh {
        pending.owner.entry.refresh(s);
    }
}

fn read_back(s: &App, review: &Review) -> bool {
    let entry = review.entry();
    if Link::current(s) != entry.link {
        return false;
    }
    let listing = if let Some(remote) = &entry.remote {
        let picked = &remote.picked;
        let Some(binding) = s.data.computer_bindings.get(&picked.fingerprint) else {
            return false;
        };
        if Some(binding.number) != picked.link
            || s.data.approval_keys.pairing_id(&picked.fingerprint) != Some(&remote.pairing)
        {
            return false;
        }
        s.data
            .project_computers
            .approval_listing(&picked.machine, &picked.fingerprint, binding)
            .filter(|(read, _)| *read > review.after)
            .map(|(_, list)| list)
    } else {
        let held = &s.data.projects;
        // Only a read started after the answer clears `refresh_due`. An
        // earlier read still in flight cannot confirm this change.
        if held.refresh_due || held.list_pending.is_some() || held.outdated || held.failed {
            return false;
        }
        held.registry.as_ref()
    };
    listing.is_some_and(|list| review.change.confirmed_by(list))
}

fn checking(s: &App, entry: &Entry) -> bool {
    if Link::current(s) != entry.link {
        return false;
    }
    if let Some(machine) = entry.machine() {
        s.data.project_computers.refreshing(machine)
    } else {
        s.data.projects.refresh_due || s.data.projects.list_pending.is_some()
    }
}

pub(super) fn settle(s: &mut App) -> bool {
    if let Some(p) = &s.panes.projects.locate.picker
        && (!p.owner.selected(s)
            || !p.owner.entry.current(s)
            || (p.owner.entry.remote.is_some()
                && !super::browse::choosing_move(s, p.owner.window, p.number)))
    {
        s.panes.projects.locate.picker = None;
    }
    let state = &s.panes.projects.locate;
    if let Some(out) = &state.pending
        && !may_send(s, out.number)
    {
        out.cancel.cancel();
    }
    let Some(review) = &state.review else {
        return false;
    };
    if !review.owner.selected(s) {
        s.panes.projects.locate.review = None;
        return true;
    }
    if review.checking {
        if checking(s, review.entry()) {
            return false;
        }
        s.panes.projects.locate.review = None;
        return true;
    }
    if review.step == Step::Unconfirmed && read_back(s, review) {
        s.panes.projects.locate.review.as_mut().unwrap().step = Step::Updated;
        return true;
    }
    if review.step.choose() && review.entry().link.is_some() && !review.entry().current(s) {
        s.panes.projects.locate.review = None;
        return true;
    }
    false
}

pub(crate) fn version_scene(s: &mut App, has_update: bool) {
    if has_update {
        model_runner_update(s, "broca");
    }
    review_scene(
        s,
        Step::Blocked(Block::Chats(
            alfonso_core::wire::projects::locate::ChatBlock::UpdateProgram(Some("broca".into())),
        )),
        "/home/ada/Current Projects/field-notes",
    );
}

pub(super) fn model_runner_update(s: &mut App, id: &str) {
    use alfonso_core::panes::settings::updates::{Computer, Finish, Pending, Section, Updates};
    *s.data.updates = Some(crate::panes::settings::UpdatesSource {
        facts: Updates {
            checked_at: None,
            own: Default::default(),
            computer: Section::Known(Computer {
                pending: vec![Pending {
                    id: id.into(),
                    name: "Model Runner".into(),
                    from: Some("1.0.0".into()),
                    to: "1.1.0".into(),
                    finish: Finish::ModuleRestarts,
                    notes: None,
                    changes: None,
                }],
                ..Default::default()
            }),
            catalog: Section::Unavailable,
        },
        record: None,
        installs: false,
        opening: None,
    });
}

fn review_scene(s: &mut App, step: Step, to: &str) {
    super::scene(s, "missing-folder");
    let window = s.windows.first_id();
    let (pane, project) = actions::detail_project(s, window).unwrap();
    let listing = s.data.projects.registry.as_mut().unwrap();
    let row = listing
        .projects
        .as_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row.id() == Some(project.as_str()))
        .unwrap();
    let root = &mut row.root_records.as_mut().unwrap()[0];
    root.registration_revision = Some("sample-revision".into());
    root.approval = None;
    let path = root.root.clone();
    let source = Source::missing(listing, &project, &path).expect("the sample’s previous location");
    let change = source.choose(to.into()).unwrap();
    s.windows.get_mut(window).gate.look_only();
    s.panes.projects.locate.review = Some(Review {
        owner: Owner {
            window,
            pane,
            visit: s.panes.projects.visit,
            entry: Entry {
                source,
                computer: "This computer".into(),
                link: None,
                list: s.data.projects.lists,
                remote: None,
            },
        },
        change,
        number: 1,
        step,
        checking: false,
        after: 0,
    });
}

pub(crate) fn git_folder_scene(s: &mut App) {
    review_scene(
        s,
        Step::GitFolder,
        "/home/ada/Current Projects/field-notes/.git/objects",
    );
}
