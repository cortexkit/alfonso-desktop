//! The folder picker of an Alfonso a paired computer holds: the Add path of
//! the holder's Folders row (`folders/there.rs`), drawn as a page of the
//! details. It is the shared folder browser (`dialog/folder_browser.rs`)
//! held by the details: core's `details_dialog::folders::browse` decides
//! what the picker shows and reads; this file feeds it what the app holds
//! now, sends its reads over the holder's own link, and sends its one Add
//! as a confirmed change through the same last checks as every paired
//! change.
//!
//! Opening the picker sends no change. Each read goes only while the
//! picker still stands on the holder, link, binding and permission it was
//! opened on; its answer lands only for the read on its way, on the page
//! still shown. Add names the open folder, listed whole by the holder, and
//! a press counts only for the folder and page it was drawn for.

use alfonso_core::panes::details_dialog::Page;
use alfonso_core::panes::details_dialog::elsewhere::{
    self as away_rules, ANOTHER_COMPUTER, Control,
};
use alfonso_core::panes::details_dialog::folder_browser as browsing;
use alfonso_core::panes::details_dialog::folders::browse::{
    self as rules, Holding, Origin, Picker, Standing,
};
use alfonso_core::panes::details_dialog::folders::{self as folder_rules, remote::Addition};
use alfonso_core::panes::details_dialog::remote_actions::{
    Action, Approval, Check, Done, Offer, Outcome, Reads, Review,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::wire::projects::{self, Listing, Project};
use alfonso_core::wire::{Op, call_options, outbox};
#[cfg(test)]
use rune::KeyEvent;
use rune::Tx;
use subc_client_rs::CallOptions;

use super::remote::{self, Subject};
use super::{Call, Opened, Reading, opened, opened_mut, send};
use crate::dialog::Dialog;
use crate::dialog::folder_browser::{self as shared, Host, Move, Seen};
use crate::shown::Shown;
use crate::source::agent_dialogs::details::Browsed;
use crate::source::agent_dialogs::details::change::{Change, Changed, Destination};
use crate::state::{App, WindowId};
use crate::ui::action::Waiting;

mod draw;
pub(super) use draw::content;

/// The holder's Add folder… on the Folders row, which opens the picker.
pub(super) const OPEN: &str = "details-folder-add-there";
/// The picker's Add, Cancel and Try again.
pub(super) const ADD: &str = "details-browse-add";
pub(super) const CANCEL: &str = "details-browse-cancel";
pub(super) const AGAIN: &str = "details-browse-again";
const WAKE: rune::WakeKey = rune::WakeKey::new(0x4445_5446_4f4c_4442);

#[derive(Default)]
pub(super) struct Feedback(Option<Face>);

struct Face {
    before: Picker,
    visit: u64,
    kind: Pressed,
    wait: Waiting,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pressed {
    Add,
    Retry,
}

fn begin_feedback(
    opened: &mut Opened,
    before: Picker,
    kind: Pressed,
    now: std::time::Instant,
    tx: &mut Tx,
) {
    if let Some(visit) = picker(opened).map(Picker::visit) {
        let wait = Waiting::start(now);
        wait.wake(now, WAKE, tx);
        opened.browse_feedback.0 = Some(Face {
            before,
            visit,
            kind,
            wait,
        });
    }
}

pub(super) fn poll_feedback(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    let Some(opened) = opened(s, here) else {
        tx.cancel_wake(WAKE);
        return false;
    };
    let Some(face) = &opened.browse_feedback.0 else {
        return false;
    };
    let pending = picker(opened).is_some_and(|picker| {
        picker.visit() == face.visit
            && standing(s, opened, picker).current()
            && match face.kind {
                Pressed::Add => picker.adding().is_some(),
                Pressed::Retry => match picker.browser().view() {
                    browsing::View::Places(load) => {
                        matches!(load, browsing::Load::Due | browsing::Load::Reading)
                    }
                    browsing::View::Folder(folder) => matches!(
                        folder.reading,
                        browsing::Reading::First | browsing::Reading::More
                    ),
                },
            }
    });
    let now = crate::gate::now(s);
    let next = if pending {
        face.wait.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, WAKE, tx);
    if next == face.wait {
        return false;
    }
    let feedback = &mut opened_mut(s, here).unwrap().browse_feedback.0;
    if next.busy() {
        feedback.as_mut().unwrap().wait = next;
    } else {
        *feedback = None;
    }
    true
}

/// The picker as the shared folder browser finds and moves it in a
/// window's details.
pub(super) enum InDetails {}

impl Host for InDetails {
    const KEY: &'static str = "details-browse";

    fn seen(s: &App, which: WindowId) -> Option<Seen<'_>> {
        let opened = opened(s, which)?;
        Some(seen_of(opened, picker(opened)?))
    }

    fn current(s: &App, which: WindowId) -> bool {
        opened(s, which).is_some_and(|opened| {
            picker(opened).is_some_and(|picker| standing(s, opened, picker).current())
        })
    }

    fn act(s: &mut App, which: WindowId, step: Move<'_>) -> bool {
        // The registry is read beside the picker, in the same dialog, rather
        // than copied for the step that changes the picker.
        let Some((picker, registry)) = opened_mut(s, which).and_then(split) else {
            return false;
        };
        let project = picker.origin.project.clone();
        let project = project.as_str();
        match step {
            Move::Step(by) => picker.step(registry, project, by).is_some(),
            Move::Type(text, now) => picker.typed(registry, project, text, now),
            Move::OpenHighlighted => picker.open_highlighted(registry, project),
            Move::OpenRow(index) => {
                let lead = picker.lead(registry, project);
                let row = picker.browser().row_at(lead.as_ref(), index);
                row.is_some_and(|row| picker.open(registry, project, &row.path))
            }
            Move::Press(path) => {
                picker.highlight_row(path);
                picker.open(registry, project, path)
            }
            Move::Up => picker.up(),
            Move::Crumb(index) => picker.open_crumb(index),
        }
    }
}

/// The picker in `opened` as the shared folder browser shows it: the
/// holder's workspace folder first on its first page, and the project's
/// folders said to be added already.
fn seen_of<'a>(opened: &'a Opened, picker: &'a Picker) -> Seen<'a> {
    let project = picker.origin.project.as_str();
    Seen {
        browser: picker.browser(),
        lead: picker.lead(registry(opened), project),
        roots: roots(opened, project),
    }
}

/// The picker the details show, when they show it.
pub(super) fn picker(opened: &Opened) -> Option<&Picker> {
    match &opened.page {
        Page::Browse(picker) => Some(picker),
        _ => None,
    }
}

fn picker_mut(opened: &mut Opened) -> Option<&mut Picker> {
    match &mut opened.page {
        Page::Browse(picker) => Some(picker),
        _ => None,
    }
}

/// The project the details show, while the Alfonso still belongs to it.
fn project<'a>(s: &App, opened: &'a Opened) -> Option<&'a str> {
    let id = opened.original.project_id.as_deref()?;
    (s.agent(opened.agent())?.project_id.as_deref() == Some(id)).then_some(id)
}

/// The holder's registry, once its list was read through the link the
/// details read it through now.
pub(super) fn registry(opened: &Opened) -> Option<&Listing> {
    listing(&opened.folders)
}

fn listing(folders: &folder_rules::Folders) -> Option<&Listing> {
    if !folders.listed_there() {
        return None;
    }
    match &folders.listing {
        Reading::Read(listing) => Some(listing),
        _ => None,
    }
}

/// The picker in `opened`, to change, beside the holder's registry it
/// reads for the first page's workspace row.
fn split(opened: &mut Opened) -> Option<(&mut Picker, Option<&Listing>)> {
    let registry = listing(&opened.folders);
    match &mut opened.page {
        Page::Browse(picker) => Some((picker, registry)),
        _ => None,
    }
}

/// The project as the holder's registry lists it.
fn listed<'a>(opened: &'a Opened, project: &str) -> Option<&'a Project> {
    registry(opened)?.project(project)
}

/// The project's folders as the holder lists them, for the rows that say
/// a folder is in it already.
pub(super) fn roots<'a>(opened: &'a Opened, project: &str) -> &'a [String] {
    listed(opened, project)
        .and_then(|project| project.roots.as_deref())
        .unwrap_or_default()
}

/// The holder's name as the details show it now.
fn holder_name(s: &App, agent: &str) -> String {
    match s.data.shown_source(agent) {
        ShownSource::Paired(holder) => holder
            .name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| ANOTHER_COMPUTER.into()),
        _ => ANOTHER_COMPUTER.into(),
    }
}

/// Whether what `picker` shows still stands: the same holder, link,
/// binding, project and permission as when it opened.
pub(super) fn standing(s: &App, opened: &Opened, picker: &Picker) -> Standing {
    let source = s.data.shown_source(opened.agent());
    let pair = match &source {
        ShownSource::Paired(holder) => Some(holder.pair()),
        _ => None,
    };
    let holding = match (&source, &pair) {
        (ShownSource::Paired(holder), Some(pair)) => Holding::Paired {
            pair,
            name: holder.name.as_deref(),
            binding: holder.agent_binding,
            link: s
                .data
                .computer_bindings
                .get(&holder.fingerprint)
                .map(|link| link.number),
        },
        (ShownSource::Local, _) => Holding::Here,
        _ => Holding::Unknown,
    };
    let browse = remote::holder_offer(s, &source, Op::CoreFolderBrowse);
    let mut standing = picker.origin.standing(holding, browse);
    // The offers the picker was opened on say whether the folder listing
    // was withdrawn since, even if it is shared again now: a withdrawal
    // the app saw only while another dialog covered the picker, or one
    // undone before the next frame, still ends it.
    let kept = match &source {
        ShownSource::Paired(holder) => opened
            .browse_catalog
            .as_ref()
            .zip(s.data.computer_bindings.get(&holder.fingerprint))
            .is_some_and(|(catalog, link)| {
                catalog.offer(link, Op::CoreFolderBrowse) == Offer::Shared
            }),
        _ => false,
    };
    if standing.current() && !kept {
        standing = Standing::Reconnected;
    }
    if standing.current() && project(s, opened) != Some(picker.origin.project.as_str()) {
        standing = Standing::Reconnected;
    }
    if standing.current() && picker.lost() {
        standing = Standing::Lost;
    }
    // A picker that ended never stands again, whatever comes back.
    picker.standing(standing)
}

/// Ends every folder picker the window `which` holds for good, shown or
/// covered by another dialog, once what it was opened on no longer holds.
/// The details' poll runs this, since a draw only reads: a lost permission
/// or a replaced link or binding clears what a picker showed, and a move
/// keeps it in sight with nothing in it acting. A covered picker that
/// still stands drops the read it has on its way, whose answer can't land
/// while it is covered, and reads the same page again once shown. A picker
/// with nothing to change is left alone, so nothing is written again.
/// Returns whether a picker changed.
pub(super) fn settle(s: &mut App, which: WindowId) -> bool {
    /// What a held picker needs.
    enum Step {
        End(Standing),
        Retire,
    }
    let window = s.windows.get(which);
    // The shown dialog first, then each covered one by its place.
    let held = window.dialog.iter().map(|dialog| (None, dialog)).chain(
        window
            .covered_dialogs
            .iter()
            .enumerate()
            .map(|(at, (dialog, _))| (Some(at), dialog)),
    );
    let due: Vec<(Option<usize>, Step)> = held
        .filter_map(|(at, dialog)| match dialog {
            Dialog::Details(opened) => {
                let picker = picker(opened)?;
                let now = standing(s, opened, picker);
                if picker.settles(&now) {
                    Some((at, Step::End(now)))
                } else if at.is_some() && picker.read_on_its_way() {
                    Some((at, Step::Retire))
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();
    let mut changed = false;
    for (at, step) in due {
        let window = s.windows.get_mut(which);
        let dialog = match at {
            None => window.dialog.as_mut(),
            Some(at) => window.covered_dialogs.get_mut(at).map(|(dialog, _)| dialog),
        };
        if let Some(Dialog::Details(opened)) = dialog
            && let Some(picker) = picker_mut(opened)
        {
            changed |= match step {
                Step::End(now) => picker.settle(&now),
                Step::Retire => picker.retire_read(),
            };
        }
    }
    changed
}

/// The control of Add folder… on the holder's Folders row: the holder
/// shares its list, its folders and the add on its current link, approvals
/// are ready, its registry lists the project with folders it may take, and
/// no other folder change is under way.
pub(super) fn opener(s: &App, opened: &Opened) -> Option<Control> {
    let addable = opened.folders.available_there()
        && project(s, opened)
            .and_then(|project| listed(opened, project))
            .is_some_and(|project| !project.without_folder() && project.roots.is_some());
    let subject = Subject {
        reads: Reads {
            addable_folder: addable,
            ..Reads::default()
        },
        ..Subject::default()
    };
    remote::control(s, opened, Action::AddFolder, &subject)
}

/// Why Add folder… can't open the picker, in the words of whatever already
/// says so, for assistive technology; none while it can, or while nothing
/// is known to say.
pub(super) fn why_not(s: &App, opened: &Opened) -> Option<String> {
    if opener(s, opened) == Some(Control::Button { enabled: true }) {
        return None;
    }
    let agent = opened.agent();
    let computer = holder_name(s, agent);
    let folders = &opened.folders;
    if folders.refresh_unread().is_some() {
        return Some(folder_rules::FAILED.into());
    }
    if folders.refresh().is_some() {
        return Some(browsing::reading(&computer));
    }
    if folders.removing().is_some() || folders.adding().is_some() {
        return Some(rules::IN_PROGRESS.into());
    }
    match &folders.listing {
        _ if !folders.listed_there() => return Some(browsing::reading(&computer)),
        Reading::Queued | Reading::InFlight => return Some(browsing::reading(&computer)),
        Reading::Failed => return Some(folder_rules::FAILED.into()),
        Reading::Read(_) => {}
    }
    let Some(project) = project(s, opened).and_then(|project| listed(opened, project)) else {
        return Some(folder_rules::FAILED.into());
    };
    if project.without_folder() {
        return Some(projects::ROOTLESS.into());
    }
    if project.roots.is_none() {
        return Some(folder_rules::FAILED.into());
    }
    let source = s.data.shown_source(agent);
    let offers = Action::AddFolder
        .requirements()
        .map(|required| required.offers)
        .unwrap_or_default();
    let offered: Vec<Offer> = offers
        .iter()
        .map(|&op| remote::holder_offer(s, &source, op))
        .collect();
    if offered.contains(&Offer::Absent) {
        return Some(rules::no_access(&computer));
    }
    let linked = match &source {
        ShownSource::Paired(holder) => s.data.computer_bindings.get(&holder.fingerprint).is_some(),
        _ => false,
    };
    if offered.contains(&Offer::Unknown) {
        return linked.then(|| rules::checking(&computer));
    }
    let approval = remote::holder_approval(s, &source);
    if approval != Approval::Ready {
        let away = super::elsewhere::away(s, agent)?;
        let name = &s.agent(agent).unwrap_or(&opened.original).name;
        return away_rules::approval_note(name, &away, approval);
    }
    None
}

/// Add folder… pressed on the holder's Folders row: the picker opens on
/// the holder's first page, which is read next. Nothing is sent but reads.
pub(super) fn open(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which) else {
        return;
    };
    if opener(s, held) != Some(Control::Button { enabled: true }) {
        return;
    }
    let ShownSource::Paired(holder) = s.data.shown_source(held.agent()) else {
        return;
    };
    let Some(link) = s.data.computer_bindings.get(&holder.fingerprint) else {
        return;
    };
    let Some(project) = project(s, held) else {
        return;
    };
    // The offers the picker opens on, which keep saying whether its folder
    // listing is withdrawn later.
    let Some(catalog) = Shown::peek(&s.data.details_actions)
        .offers
        .catalog(&holder.fingerprint, link)
        .cloned()
    else {
        return;
    };
    let origin = Origin {
        at: ComputerLink {
            pair: holder.pair(),
            generation: link.number,
        },
        computer: holder_name(s, held.agent()),
        binding: holder.agent_binding,
        project: project.to_owned(),
    };
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    opened.change_page(Page::Browse(Box::new(Picker::new(origin))));
    opened.browse_catalog = Some(catalog);
    crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    tx.instant();
}

/// Closes the picker back to the details' rows, with the keyboard back on
/// Add folder… when it can take it, and otherwise on the details, until
/// the Folders row's list read again lets it.
pub(super) fn close(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_mut(s, which).filter(|opened| picker(opened).is_some()) else {
        return false;
    };
    opened.change_page(Page::Rows);
    refocus_after_close(s, which, tx);
    tx.instant();
    true
}

fn refocus_after_close(s: &mut App, which: WindowId, tx: &mut Tx) {
    let ready = opened(s, which)
        .is_some_and(|opened| opener(s, opened) == Some(Control::Button { enabled: true }));
    if let Some(opened) = opened_mut(s, which) {
        opened.refocus_add = !ready;
    }
    let target = if ready { OPEN } else { crate::dialog::SURFACE };
    crate::ui::focus_when_shown(tx, target);
}

/// Once the Folders row's list is read again after the picker closed, the
/// keyboard goes back to Add folder… if it can take it, unless the person
/// has moved it since.
pub(super) fn refocus(s: &mut App, which: WindowId, tx: &mut Tx) {
    let Some(opened) = opened(s, which).filter(|opened| opened.refocus_add) else {
        return;
    };
    if opener(s, opened) != Some(Control::Button { enabled: true }) {
        return;
    }
    let untouched = tx.focused().is_none_or(|key| key == crate::dialog::SURFACE);
    if let Some(opened) = opened_mut(s, which) {
        opened.refocus_add = false;
    }
    if untouched {
        crate::ui::focus_when_shown(tx, OPEN);
    }
}

/// Whether the picker has a read to send now: one is due, and the picker
/// still stands where it opened.
pub(super) fn reads_due(s: &App, opened: &Opened) -> bool {
    picker(opened)
        .is_some_and(|picker| picker.due().is_some() && standing(s, opened, picker).current())
}

/// Starts the picker's due read, pushed onto `calls` for the page visit
/// `phase`.
pub(super) fn begin_reads(opened: &mut Opened, calls: &mut Vec<(Call, usize)>, phase: usize) {
    if let Some(picker) = picker_mut(opened)
        && let Some((request, read)) = picker.start()
    {
        calls.push((Call::Browse(read, request), phase));
    }
}

/// The holder's answer to the picker's read numbered `request`, sent from
/// the page visit `phase`. It lands only on that visit's picker, while it
/// still stands where it opened, for the read still on its way.
pub(super) fn browsed(
    s: &mut App,
    which: WindowId,
    phase: usize,
    request: u64,
    answer: Browsed,
    tx: &mut Tx,
) -> bool {
    let Some(held) = opened(s, which).filter(|held| held.phase == phase) else {
        return false;
    };
    let Some(picker) = picker(held) else {
        return false;
    };
    if !standing(s, held, picker).current() {
        return false;
    }
    let Some(picker) = opened_mut(s, which).and_then(picker_mut) else {
        return false;
    };
    let landed = match answer {
        Browsed::Places(result) => picker.finish_places(request, result),
        Browsed::Page(result) => match picker.finish_page(request, result) {
            Some(moved) => {
                if moved {
                    shared::show_highlight::<InDetails>(s, which, tx);
                }
                true
            }
            None => false,
        },
    };
    if landed {
        tx.instant();
    }
    landed
}

/// Whether Try again can read the view again: its read failed, the picker
/// still stands, and the holder shares its folders on its link now.
fn can_retry(s: &App, opened: &Opened) -> bool {
    let Some(picker) = picker(opened) else {
        return false;
    };
    let failed = match picker.view() {
        browsing::View::Places(browsing::Load::Failed(_)) => true,
        browsing::View::Folder(open) => matches!(open.reading, browsing::Reading::Failed(_)),
        browsing::View::Places(_) => false,
    };
    failed
        && picker.adding().is_none()
        && standing(s, opened, picker).current()
        && remote::control(
            s,
            opened,
            Action::CheckAgain(Check::Browse),
            &Subject::default(),
        ) == Some(Control::Button { enabled: true })
}

/// Try again: the view's read goes once more, on the press alone.
fn retry(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !opened(s, which).is_some_and(|opened| can_retry(s, opened)) {
        return;
    }
    let now = crate::gate::now(s);
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    let Some(picker) = picker_mut(opened) else {
        return;
    };
    let before = picker.clone();
    if picker.retry() {
        begin_feedback(opened, before, Pressed::Retry, now, tx);
        tx.instant();
    }
}

/// What Add shows, for the folder and view it was drawn for when given:
/// enabled only for the open folder the holder listed whole, not in the
/// project yet, while the picker stands where it opened and the holder's
/// offers, approvals and the folder's conflict key all allow it.
pub(super) fn add_control(s: &App, opened: &Opened, drawn: Option<(&str, u64)>) -> Option<Control> {
    let picker = picker(opened)?;
    let project = project(s, opened)?;
    let addable = picker
        .addable(listed(opened, project))
        .filter(|(path, _)| {
            alfonso_core::panes::projects::project_folder::check_listed(path).is_ok()
        })
        .filter(|addable| drawn.is_none_or(|drawn| drawn == *addable));
    let eligible = addable.is_some()
        && standing(s, opened, picker).current()
        && opened.folders.available_there();
    let subject = Subject {
        reads: Reads {
            addable_folder: eligible,
            ..Reads::default()
        },
        root: addable.map(|(path, _)| path),
        ..Subject::default()
    };
    remote::control(s, opened, Action::AddFolder, &subject)
}

/// How long the Add may take: the holder may ask the person here to
/// confirm it first, which can take up to 270 seconds.
fn paired_options() -> CallOptions {
    alfonso_core::wire::operation_options(Op::ProjectAddRoot, call_options(), None)
}

/// Whether the Add on its way from the dialog `review` was made on still
/// adds the folder the picker shows, on the same view, listed whole and not
/// in the project, while the picker stands where it opened and approvals
/// are still ready: the last check before it is sent, and at every poll
/// until it is.
fn addition_holds(s: &App, review: &Review<WindowId>) -> bool {
    let Some(opened) = opened(s, review.window) else {
        return false;
    };
    let Some(picker) = picker(opened) else {
        return false;
    };
    let Some(adding) = picker.adding() else {
        return false;
    };
    let Some(project) = project(s, opened).and_then(|project| listed(opened, project)) else {
        return false;
    };
    adding.visit == picker.visit()
        && picker
            .complete()
            .is_some_and(|listed| listed.path == adding.path)
        && !project.without_folder()
        && project
            .roots
            .as_deref()
            .is_some_and(|roots| !roots.contains(&adding.path))
        && standing(s, opened, picker).current()
        && remote::holder_approval(s, &review.source) == Approval::Ready
}

/// Add pressed for the open folder `path` on the view numbered `visit`,
/// drawn as `drawn`. The press covers only that folder, project and
/// computer: they are checked again, and the holder is asked once.
pub(super) fn add(s: &mut App, tx: &mut Tx, drawn: &Review<WindowId>, path: &str, visit: u64) {
    let which = s.windows.id_of(tx.window_key());
    let ShownSource::Paired(holder) = &drawn.source else {
        return;
    };
    let Some(project) = drawn.project.clone() else {
        return;
    };
    let pair = holder.pair();
    let Some(key) = Action::AddFolder.conflict_key(&pair, &drawn.agent, Some((&project, path)))
    else {
        return;
    };
    let write = projects::Write::add_root(&project, path);
    let press = s.press_kind(ADD, tx);
    let Some(pressed) = remote::press(
        s,
        which,
        ADD,
        drawn,
        Action::AddFolder,
        None,
        |s, opened| add_control(s, opened, Some((path, visit))),
        write.operation(),
        press,
    ) else {
        return;
    };
    let attempt = outbox::new_id();
    let at = ComputerLink {
        pair,
        generation: pressed.catalog.binding_number(),
    };
    let now = crate::gate::now(s);
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    if let Some(picker) = picker_mut(opened) {
        let before = picker.clone();
        picker.start_adding(path, visit, &attempt);
        begin_feedback(opened, before, Pressed::Add, now, tx);
    }
    opened.folders.start_addition(Addition {
        root: path.to_owned(),
        at,
        attempt: attempt.clone(),
    });
    let change = Change {
        pressed,
        destination: Destination::Holder,
        op: Op::ProjectAddRoot,
        params: write.request().params().clone(),
        options: paired_options(),
        key,
        attempt,
        reads: addition_holds,
    };
    send(s, Call::Change(Box::new(change)), tx);
}

/// How an Add pressed in the window `which` ended, while the dialog still
/// shows the holder and project it was pressed for. A success, or an
/// answer that was lost, closes the picker and reads the holder's list
/// again where the Add went; nothing is sent again by itself. A refusal
/// keeps the picker open and says why.
pub(super) fn changed(s: &mut App, which: WindowId, changed: Changed, tx: &mut Tx) -> bool {
    if !remote::accepts(s, which, &changed.review) {
        return false;
    }
    let attempt = changed.attempt.as_str();
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let pressed_here = picker(opened)
        .and_then(Picker::adding)
        .is_some_and(|adding| adding.attempt == attempt);
    match changed.outcome {
        Outcome::Done(done) => {
            let lost = !matches!(done, Done::RootAdded(_));
            if !opened.folders.addition_answered(attempt, lost) {
                return false;
            }
            if pressed_here {
                close(s, tx);
            }
        }
        Outcome::Uncertain => {
            if !opened.folders.addition_answered(attempt, true) {
                return false;
            }
            if pressed_here {
                close(s, tx);
            }
        }
        Outcome::Refused(refusal) => {
            let failure = rules::add_failure(&refusal.code, refusal.detail.as_ref());
            if !opened
                .folders
                .addition_ended(attempt, Some(failure.clone()), !pressed_here)
            {
                return false;
            }
            if let Some(picker) = picker_mut(opened) {
                picker.add_ended(attempt, Some(failure));
            }
        }
        Outcome::Unsent(_) => {
            if !opened.folders.addition_ended(attempt, None, false) {
                return false;
            }
            if let Some(picker) = picker_mut(opened) {
                picker.add_ended(attempt, None);
            }
        }
    }
    tx.instant();
    true
}

/// Add pressed as the picker's button presses it, drawn as `drawn` for the
/// folder `path` on the view numbered `visit`, for a test.
#[cfg(test)]
pub(crate) fn press_add(
    s: &mut App,
    tx: &mut Tx,
    drawn: &Review<WindowId>,
    path: &str,
    visit: u64,
) {
    add(s, tx, drawn, path, visit);
}

/// The picker open in `which`, for a test.
#[cfg(test)]
pub(crate) fn picker_in(s: &App, which: WindowId) -> Option<&Picker> {
    picker(opened(s, which)?)
}

/// Add folder… pressed in the window a handler runs in, for a test.
#[cfg(test)]
pub(crate) fn open_for_test(s: &mut App, tx: &mut Tx) {
    open(s, tx);
}

/// A key the picker takes, in the window a handler runs in, for a test.
#[cfg(test)]
pub(crate) fn key_for_test(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    shared::key::<InDetails>(s, ev, tx)
}

/// The key of the list's row at `index`, for a test.
#[cfg(test)]
pub(crate) fn row_key_for_test(index: usize) -> String {
    shared::row_key::<InDetails>(index)
}

/// Whether Add folder… can open the picker in `which`, for a test.
#[cfg(test)]
pub(crate) fn opener_ready(s: &App, which: WindowId) -> bool {
    opened(s, which)
        .is_some_and(|opened| opener(s, opened) == Some(Control::Button { enabled: true }))
}

/// The holder's registry, as the Folders row holds it in `which`, becomes
/// `listing`, as a read of it again would leave it, for a test.
#[cfg(test)]
pub(crate) fn replace_registry(s: &mut App, which: WindowId, listing: Listing) {
    if let Some(opened) = opened_mut(s, which) {
        opened.folders.listing = Reading::Read(listing);
    }
}
