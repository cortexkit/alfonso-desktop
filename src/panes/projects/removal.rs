//! Removing a project or workspace. The menu only asks for a preview. The
//! confirming press belongs to that opening on that connection, and the
//! service checks the preview's digest again after the device confirms the removal.

use alfonso_core::{
    panes::projects::removal::{self as rules, editor::Stop},
    wire::{
        outbox,
        projects::{
            Project,
            removal::{Failure, Plan, Registration, Target as Subject},
        },
    },
};
use rune::{El, Tx, col, text};

use super::{Action, Pick, Target, visible};
use crate::{
    dialog::{
        self, BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action,
        one_holder::{By, Held},
    },
    menu,
    shown::Shown,
    source::projects::{self as source, Link, Read},
    state::{App, InWindow, WindowId},
    ui::scale::{BODY, HEADING, LABEL, S6, S12, S16, TEXT},
};

// The review of removing a project with a choice of its records, what runs
// it on the daemon, and its results.
pub(crate) mod live;
pub(crate) mod results;
pub(crate) mod review;
mod scenes;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("projects-removal-blocked-archived", |s| {
        super::scenes::removal_stop(s, "blocked-archived")
    }),
    ("projects-removal-records", |s| scenes::records(s, false)),
    ("projects-removal-records-long", |s| {
        scenes::records(s, true)
    }),
];

/// Whether Remove project… opens the review that also deletes the project's
/// chats, memories and other records instead of the review that removes only
/// the registration, where this computer serves it.
const RECORDS_REVIEW: bool = false;

#[cfg(test)]
thread_local! {
    static SWITCHED: std::cell::Cell<bool> = const { std::cell::Cell::new(RECORDS_REVIEW) };
}

/// Turns the records review on or off for this test's thread.
#[cfg(test)]
pub(crate) fn switch_records_review(on: bool) {
    SWITCHED.set(on);
}

fn records_review() -> bool {
    #[cfg(test)]
    {
        SWITCHED.get()
    }
    #[cfg(not(test))]
    {
        RECORDS_REVIEW
    }
}

enum Stage {
    Reading,
    ReadingAgain(Box<Plan>),
    Ready(Box<Plan>),
    Sending(Box<Plan>),
    CannotAsk(Box<Plan>),
    ReadyAfterSetup(Box<Plan>),
    Finished,
    Stopped(String),
    Blocked { words: String, id: String },
    ReviewStopped(Stop),
}

pub struct Opened {
    number: u64,
    pane: u64,
    view: String,
    pick: Pick,
    name: String,
    link: Option<Link>,
    epoch: u64,
    stage: Stage,
    /// What the first reads brought while this opening is to become the
    /// review that also deletes records.
    start: Option<live::Start>,
    /// The registration as listed when the wider review began. A new review
    /// from a stop can't silently take a changed registration in its place.
    project: Option<Project>,
}

impl Opened {
    pub(crate) fn held(&self) -> Held {
        Held::Registration(self.pick.clone())
    }

    pub(crate) fn return_focus(&self) -> String {
        if matches!(self.stage, Stage::Finished) {
            return crate::holder::pane_key(self.pane);
        }
        match &self.pick {
            Pick::Project(id) => Action::More(id.clone()).id(),
            Pick::Workspace(id) => Action::WorkspaceMore(id.clone()).id(),
            _ => crate::holder::pane_key(self.pane),
        }
    }

    fn current(&self, s: &App, window: WindowId) -> bool {
        let held = &s.data.projects;
        self.link.is_some()
            && self.link == Link::current(s)
            && self.view == s.view_of(window).id
            && visible(s, window) == Some(self.pane)
            && s.windows.get(window).panes.projects.cursor.as_ref() == Some(&self.pick)
            && self.epoch == held.facts_epoch
            && !held.failed
            && !held.refresh_due
            && held.list_pending.is_none()
            && held
                .registry
                .as_ref()
                .is_some_and(|r| rules::matches(r, &self.pick, &self.name))
    }
}

pub(super) fn item(pane: u64, pick: Pick, name: &str) -> menu::Item {
    let name = name.to_owned();
    let label = if matches!(pick, Pick::Project(_)) {
        "Remove project…"
    } else {
        "Remove workspace…"
    };
    let mut item = menu::Item::action(label, move |s, tx| {
        open(s, pane, pick.clone(), name.clone(), tx)
    });
    item.destructive = true;
    item
}

const CHANGED: &str = "The details changed. Close this review and check the list again.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Automatic,
    Records,
    Registration,
}

const CONFIRM_CONTROL: &str = "Remove project or workspace";

pub(super) fn open(s: &mut App, pane: u64, pick: Pick, name: String, tx: &mut Tx) {
    let Some(target) = rules::subject(&pick) else {
        return;
    };
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get(window);
    if tx.key_repeat()
        || state.dialog.is_some()
        || state.menu.is_some()
        || s.panes.projects.prompted_write_pending()
        || state.panes.projects.cursor.as_ref() != Some(&pick)
        || visible(s, window) != Some(pane)
    {
        return;
    }
    let held = Held::Registration(pick.clone());
    if s.forward_to_holder(&held, tx) {
        return;
    }
    let opened = prepare(s, window, pane, pick, name, &target, Mode::Automatic);
    let number = opened.number;
    s.open_held(&held, By::Press(tx), |_| {
        Some(Dialog::RemoveRegistration(Box::new(opened)))
    });
    first_reads(s, window, number, target, tx);
}

fn prepare(
    s: &mut App,
    window: WindowId,
    pane: u64,
    pick: Pick,
    name: String,
    target: &Subject,
    mode: Mode,
) -> Opened {
    s.panes.projects.serial += 1;
    let start = (mode != Mode::Registration)
        .then(|| live::offered(s, window, target, mode == Mode::Records))
        .flatten();
    let project = match target {
        Subject::Project(id) if start.is_some() || mode == Mode::Records => s
            .data
            .projects
            .registry
            .as_ref()
            .and_then(|list| list.project(id))
            .cloned(),
        _ => None,
    };
    let mut opened = Opened {
        number: s.panes.projects.serial,
        pane,
        view: s.view_of(window).id.clone(),
        pick,
        name,
        link: Link::current(s),
        epoch: s.data.projects.facts_epoch,
        stage: Stage::Reading,
        start,
        project,
    };
    if !opened.current(s, window) {
        opened.stage =
            Stage::Stopped("The list isn’t current. Check the connection and try again.".into());
        Shown::quiet(&mut s.data.projects).refresh_due = true;
    } else if mode == Mode::Records && opened.start.is_none() {
        opened.stage = Stage::ReviewStopped(Stop::Roster);
    }
    opened
}

fn first_reads(s: &mut App, window: WindowId, number: u64, target: Subject, tx: &mut Tx) {
    if let Some(opened) =
        top(s, window).filter(|o| o.number == number && matches!(o.stage, Stage::Reading))
    {
        let link = opened.link.clone().filter(|_| opened.start.is_some());
        source::read(s, Read::Removal(number, target));
        crate::source::magic_context::look_for_removed(s);
        if let Some(link) = link {
            source::removal_review::this_computer(s, &link, number);
        }
    }
    tx.instant();
}

/// A stopped review can only open a new question, never spend a press on
/// removal. The new question owns its reads and has no choices to carry over.
fn start_over(s: &mut App, number: u64, revision: Option<u64>, mode: Mode, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).menu.is_some() {
        return;
    }
    let (pane, view, pick, name, project, plan) = match revision {
        Some(revision) => {
            let Some((pane, pick, live)) = review::stopped_at(s, window, number, revision) else {
                return;
            };
            let Registration::Project { project, .. } = &live.plan.registration else {
                return;
            };
            (
                pane,
                &live.view,
                pick,
                &project.name,
                live.project.as_ref(),
                Some(&live.plan),
            )
        }
        None => {
            let Some(o) = top(s, window).filter(|o| {
                o.number == number
                    && matches!(
                        &o.stage, Stage::ReviewStopped(stop) if stop.offers_new_review()
                    )
            }) else {
                return;
            };
            (
                o.pane,
                &o.view,
                &o.pick,
                &o.name,
                o.project.as_ref(),
                live::start_plan(o),
            )
        }
    };
    let Some(Subject::Project(id)) = rules::subject(pick) else {
        return;
    };
    let changed = s.data.projects.registry.as_ref().and_then(|list| {
        let current = list.project(&id);
        if list.projects.is_some() && current.is_none() {
            Some(Stop::Refused("not_found".into()))
        } else if !rules::matches(list, pick, name)
            || current != project
            || plan.is_some_and(|plan| !rules::agrees(plan, list))
        {
            Some(Stop::Changed)
        } else {
            None
        }
    });
    let changed = changed.or((s.view_of(window).id != *view
        || visible(s, window) != Some(pane)
        || s.windows.get(window).panes.projects.cursor.as_ref() != Some(pick))
    .then_some(Stop::Changed));
    let (pick, name) = (pick.clone(), name.clone());
    // A second click of the one that opened a question must not confirm it.
    let control = if mode == Mode::Records {
        review::CONFIRM
    } else {
        CONFIRM_CONTROL
    };
    if s.press_kind(control, tx) == alfonso_core::gate::Press::Refused {
        return;
    }
    let target = Subject::Project(id);
    let mut opened = prepare(s, window, pane, pick, name, &target, mode);
    if let Some(stop) = changed {
        opened.stage = Stage::ReviewStopped(stop);
    }
    let number = opened.number;
    s.open_dialog(window, Dialog::RemoveRegistration(Box::new(opened)));
    first_reads(s, window, number, target, tx);
}

pub(super) fn stopped_scene(s: &mut App, pane: u64, project: &Project, stop: Stop) {
    let window = s.windows.first_id();
    let Some(id) = project.id() else { return };
    s.open_dialog(
        window,
        Dialog::RemoveRegistration(Box::new(Opened {
            number: 1,
            pane,
            view: s.view_of(window).id.clone(),
            pick: Pick::Project(id.into()),
            name: project.name.clone(),
            link: None,
            epoch: 0,
            stage: Stage::ReviewStopped(stop),
            start: None,
            project: Some(project.clone()),
        })),
    );
}

fn top(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::RemoveRegistration(o) => Some(o),
        _ => None,
    }
}

/// A confirmation can cover the review while a reply is on its way.
/// Only replies can reach a covered review; presses still require `top`.
fn held(s: &App, window: WindowId) -> Option<&Opened> {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::RemoveRegistration(opened) => Some(opened.as_ref()),
            _ => None,
        })
}

fn owner(s: &App, number: u64) -> Option<(WindowId, &Opened)> {
    s.windows.ids().into_iter().find_map(|window| {
        let opened = held(s, window)?;
        (opened.number == number).then_some((window, opened))
    })
}

fn show(s: &mut App, window: WindowId, number: u64, stage: Stage) {
    if let Some(opened) = live::opened_mut(s, window, number) {
        opened.stage = stage;
    }
}

fn stopped(s: &App, failure: &Failure, sent: bool) -> Stage {
    let mut words = rules::problem(failure, sent).to_owned();
    if let Failure::InUse(ids) = failure {
        let names: Vec<_> = ids
            .iter()
            .filter_map(|id| s.data.fleet.agents.get(id.as_str()))
            .map(|a| a.display_name.as_str())
            .collect();
        if !names.is_empty() {
            words.push_str("\n\n");
            words.push_str(&names.join(", "));
        }
    }
    match failure {
        Failure::InUse(ids) if ids.len() == 1 => Stage::Blocked {
            words,
            id: ids[0].clone(),
        },
        _ => Stage::Stopped(words),
    }
}

pub(super) fn previewed(s: &mut App, number: u64, result: Result<Box<Plan>, Failure>) {
    let Some((window, opened)) = owner(s, number) else {
        return;
    };
    if !matches!(opened.stage, Stage::Reading | Stage::ReadingAgain(_))
        || !opened.current(s, window)
    {
        return;
    }
    if opened.start.is_some() {
        return live::previewed(s, window, number, result);
    }
    let stage = match result {
        Ok(plan)
            if s.data
                .projects
                .registry
                .as_ref()
                .is_some_and(|r| rules::agrees(&plan, r))
                && match &opened.stage {
                    Stage::ReadingAgain(was) => {
                        plan.registration == was.registration
                            && plan.shared == was.shared
                            && plan.computers == was.computers
                            && plan.effects == was.effects
                    }
                    _ => true,
                } =>
        {
            Stage::Ready(plan)
        }
        Ok(_) => {
            Shown::quiet(&mut s.data.projects).refresh_due = true;
            Stage::Stopped(CHANGED.into())
        }
        Err(failure) => stopped(s, &failure, false),
    };
    show(s, window, number, stage);
}

/// Refresh the registry even if the answer was lost or the dialog closed
/// during confirmation. Never resend the removal automatically.
pub(super) fn finished(s: &mut App, number: u64, result: Result<u64, Failure>) {
    if s.panes.projects.sending != Some(Target::Removal(number)) {
        return;
    }
    s.panes.projects.sending = None;
    Shown::quiet(&mut s.data.projects).refresh_due = true;
    let Some((window, opened)) = owner(s, number) else {
        return;
    };
    let Stage::Sending(plan) = &opened.stage else {
        return;
    };
    let stage = match result {
        Ok(_) => Stage::Finished,
        Err(Failure::CannotAsk) => {
            let stage = Stage::CannotAsk(plan.clone());
            s.data.operator_prompt_after_refusal(true);
            s.wake_for_poll();
            stage
        }
        Err(error) => stopped(s, &error, true),
    };
    show(s, window, number, stage);
}

pub(super) fn settle(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        changed |= refresh_after_setup(s, window);
        if let Some(o) = held(s, window)
            && matches!(
                o.stage,
                Stage::Reading | Stage::ReadingAgain(_) | Stage::Ready(_)
            )
            && !o.current(s, window)
        {
            let stage = match &o.start {
                None => Stage::Stopped(CHANGED.to_owned()),
                Some(_) if o.link != Link::current(s) => Stage::ReviewStopped(Stop::Roster),
                Some(_) => Stage::ReviewStopped(Stop::Changed),
            };
            show(s, window, o.number, stage);
            changed = true;
        }
    }
    changed
}

pub(crate) fn after_operator_setup(s: &mut App, window: WindowId) -> bool {
    let mut changed = live::after_operator_setup(s, window);
    if let Some(opened) = held(s, window)
        && let Stage::CannotAsk(plan) = &opened.stage
    {
        show(
            s,
            window,
            opened.number,
            Stage::ReadyAfterSetup(plan.clone()),
        );
        changed = true;
    }
    changed
}

/// A refusal of a removal still owes the registry a read. Wait for it before
/// checking that the item is unchanged and asking for a fresh preview.
fn refresh_after_setup(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = held(s, window) else {
        return false;
    };
    let Stage::ReadyAfterSetup(plan) = &opened.stage else {
        return false;
    };
    let number = opened.number;
    let held = &s.data.projects;
    if opened.link.is_some()
        && opened.link == Link::current(s)
        && (held.refresh_due || held.list_pending.is_some())
    {
        return false;
    }
    if opened.link.is_none()
        || opened.link != Link::current(s)
        || s.view_of(window).id != opened.view
        || visible(s, window) != Some(opened.pane)
        || s.windows.get(window).panes.projects.cursor.as_ref() != Some(&opened.pick)
        || held.failed
        || !held
            .registry
            .as_ref()
            .is_some_and(|list| rules::agrees(plan, list))
    {
        show(s, window, number, Stage::Stopped(CHANGED.into()));
        return true;
    }
    let target = plan.target();
    let epoch = held.facts_epoch;
    let stage = Stage::ReadingAgain(plan.clone());
    let opened = live::opened_mut(s, window, number).expect("the removal question");
    opened.epoch = epoch;
    opened.stage = stage;
    source::read(s, Read::Removal(number, target));
    true
}

fn confirm(s: &mut App, number: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = top(s, window) else { return };
    let Stage::Ready(plan) = &opened.stage else {
        return;
    };
    if tx.key_repeat()
        || number != opened.number
        || !opened.current(s, window)
        || s.panes.projects.prompted_write_pending()
        || !s
            .data
            .projects
            .registry
            .as_ref()
            .is_some_and(|r| rules::agrees(plan, r))
    {
        return;
    }
    let (request, operation) = plan.removal(&outbox::new_id());
    let plan = (**plan).clone();
    if !s.allows(CONFIRM_CONTROL, &operation, tx) {
        return;
    }
    show(s, window, number, Stage::Sending(Box::new(plan.clone())));
    s.panes.projects.sending = Some(Target::Removal(number));
    source::remove(s, number, plan, request);
}

fn review(s: &App, plan: &Plan) -> El {
    let lines = rules::consequences(plan);
    if matches!(plan.registration, Registration::Project { .. }) {
        // An older Magic Context doesn't list its projects, so Memories
        // can't show them.
        let listed = s.data.magic_context.removed.lists() == Some(true);
        return review::consequences(s, &lines, rules::left_behind(plan, listed));
    }
    let p = &s.palette;
    let mut body = col().min_w(0.).w_full().gap(S12);
    for line in lines {
        body = body.child(text(line).font(BODY).color(p.ink).min_w(0.).wrap_anywhere());
    }
    if let Registration::Workspace {
        projects, total, ..
    } = &plan.registration
        && !projects.is_empty()
    {
        let mut group = col().w_full().min_w(0.).gap(S6);
        for project in projects {
            group = group.child(
                text(project.name.clone())
                    .font(LABEL)
                    .color(p.ink)
                    .min_w(0.)
                    .wrap_anywhere(),
            );
        }
        let rest = *total - projects.len() as u64;
        if rest > 0 {
            group = group.child(text(format!("And {rest} more")).font(TEXT).color(p.ink_2));
        }
        body = body.child(group);
    }
    if plan.computers.iter().any(|pc| pc.folders > 0) {
        let known = super::computers::Known::new(s);
        let here = s.data.project_computers.this_computer();
        let mut group = col().w_full().min_w(0.).gap(S6);
        for pc in plan.computers.iter().filter(|pc| pc.folders > 0) {
            // A preview can omit the name even for a paired computer.
            let name = if here == Some(pc.machine_id.as_str()) {
                Some(known.here())
            } else {
                known.peer(&pc.machine_id)
            }
            .or_else(|| pc.name.as_deref().map(str::trim).filter(|n| !n.is_empty()))
            .unwrap_or("Unnamed computer");
            let folders = super::draw::number(pc.folders as usize, "folder", "folders");
            group = group.child(
                text(format!("{name} · {folders}"))
                    .font(LABEL)
                    .color(p.ink)
                    .min_w(0.)
                    .wrap_anywhere(),
            );
        }
        body = body.child(group);
    }
    body.child(
        text(rules::VERIFY)
            .font(TEXT)
            .color(p.ink_2)
            .min_w(0.)
            .wrap(),
    )
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    if let Stage::ReviewStopped(stop) = &opened.stage
        && stop.offers_new_review()
    {
        return review::stopped_frame(s, &opened.name, &stop.text(), opened.number, None);
    }
    let p = &s.palette;
    let project = matches!(opened.pick, Pick::Project(_));
    let title = if project {
        "Remove project"
    } else {
        "Remove workspace"
    };
    let mut foot = Foot::new([]);
    foot.hide_escape_hint();
    let question = matches!(
        opened.stage,
        Stage::Ready(_) | Stage::Reading | Stage::ReadingAgain(_) | Stage::ReadyAfterSetup(_)
    );
    foot.cancel = question;
    foot.actions.push(
        foot_action(
            s,
            "remove-registration-close",
            if question { "Cancel" } else { "Close" },
            Weight::Plain,
        )
        .bind(|el| {
            el.focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(dialog::close_pressed)
        }),
    );
    let details_action = if project {
        match &opened.stage {
            Stage::ReviewStopped(Stop::Blocked { id: Some(id), .. })
            | Stage::Blocked { id, .. } => review::details_button(s, id, opened.number, None),
            _ => None,
        }
    } else {
        None
    };
    let opens_details = details_action.is_some();
    foot.actions.extend(details_action);
    let line = |words: &str| {
        text(words.to_owned())
            .font(BODY)
            .color(p.ink_2)
            .min_w(0.)
            .wrap_anywhere()
    };
    let details = match &opened.stage {
        Stage::Reading | Stage::ReadingAgain(_) | Stage::ReadyAfterSetup(_) => {
            line("Checking what will change…")
        }
        Stage::Ready(plan) => {
            let number = opened.number;
            foot.actions.push(
                foot_action(s, "remove-registration-confirm", title, Weight::Danger)
                    .bind(|mut el| {
                        if project {
                            el = el.label(format!("{title}. {}", rules::VERIFY));
                        }
                        el.focusable(true)
                            .tab_index(BODY_TAB)
                            .press_on_return()
                            .on_press(move |s: &mut App, tx: &mut Tx| confirm(s, number, tx))
                    })
                    .for_review(number, 0, None, None, true),
            );
            review(s, plan)
        }
        Stage::Sending(_) => line("Waiting for you to verify it\u{2019}s you…"),
        Stage::CannotAsk(_) => {
            let today = rules::problem(&Failure::CannotAsk, true);
            let offer = crate::ui::setup_offer::unavailable(s, today);
            crate::ui::setup_offer::element(
                s,
                "remove-registration-setup-operator-prompt",
                &offer,
                line,
            )
        }
        Stage::Stopped(words) => line(words),
        Stage::Blocked { words, id } if project => {
            line(&review::blocker_words(s, id).unwrap_or_else(|| words.clone()))
        }
        Stage::Blocked { words, .. } => line(words),
        Stage::ReviewStopped(stop) => {
            let words = match (project, stop) {
                (true, Stop::Blocked { id: Some(id), .. }) => review::blocker_words(s, id),
                _ => None,
            }
            .unwrap_or_else(|| stop.text());
            line(&words)
        }
        Stage::Finished => line(if project {
            "Project removed. No files were deleted."
        } else {
            "Workspace removed. No projects or files were deleted."
        }),
    };
    let mut head = Head::new(s, title);
    let project_review = project && matches!(opened.stage, Stage::Ready(_));
    if project_review {
        head.subtitle = Some(opened.name.clone());
    }
    Frame {
        // The dialog keeps its width when the wider review takes its place.
        width: if opened.start.is_some() {
            review::WIDTH
        } else {
            500.
        },
        label: format!("{title}: {}", opened.name),
        ground: Ground::Flat(p.sheet),
        focus_surface: !opens_details,
        scroll: true,
        head,
        body: col()
            .padding(S16)
            .w_full()
            .min_w(0.)
            .gap(S12)
            .children((!project_review).then(|| {
                text(opened.name.clone())
                    .font(HEADING)
                    .color(p.ink)
                    .min_w(0.)
                    .wrap_anywhere()
                    .role("heading")
            }))
            .child(details),
        foot,
    }
}
