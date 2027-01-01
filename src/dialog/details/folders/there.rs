//! The project folders on the computer that runs this Alfonso. That
//! computer resolves the starting path. Core's `details_dialog::folders::remote`
//! uses the answer to protect every folder the start depends on. A press
//! can remove a different folder from the project, and Add folder… opens
//! the picker of that computer's own folders (`browse.rs`), whose one Add
//! adds the folder it shows.

use std::rc::Rc;

use alfonso_core::panes::details_dialog::computer::At;
use alfonso_core::panes::details_dialog::elsewhere::Control;
use alfonso_core::panes::details_dialog::folders::{
    self as rules,
    remote::{self as there, Question, Removal, StartCheck, Working},
};
use alfonso_core::panes::details_dialog::remote_actions::{
    Action, Check, ConflictKey, Done, Offer, Outcome, Pair, Reads, Review,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::wire::{Op, call_options, outbox, projects};
use rune::{El, GrowthSpec, Tx, col, row};
use subc_client_rs::CallOptions;

use super::super::remote::{self, Subject};
use super::super::window::cards::{card, listed as listed_card};
use super::super::{Call, Opened, Reading, browse, draw, opened, opened_mut, send};
use super::{LONG_ROW, Press, RemoveButton, folder_card, long_folder, remove_key, said};
use crate::dialog::Weight;
use crate::shown::{Shown, ShownBy};
use crate::source::agent_dialogs::details::FolderAsk;
use crate::source::agent_dialogs::details::change::{Change, Changed, Destination, Proof};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Waiting;

/// Check again under a list, or a starting folder, that couldn't be read.
const AGAIN: &str = "details-folder-again";
const CHECK_WAKE: rune::WakeKey = rune::WakeKey::new(0x4445_5446_4f4c_4443);
const REMOVE_WAKE: rune::WakeKey = rune::WakeKey::new(0x4445_5446_4f4c_4452);

#[derive(Default)]
pub(in crate::dialog::details) struct Feedback {
    check: Option<CheckFace>,
    removal: Option<RemoveFace>,
}

struct CheckFace {
    subject: Again,
    known: Result<(String, Vec<String>, StartCheck), (&'static str, bool)>,
    wait: Waiting,
}

#[derive(Clone)]
struct RemoveFace {
    root: String,
    notice: Option<(String, bool)>,
    wait: Waiting,
}

pub(in crate::dialog::details) fn poll_feedback(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    let Some(opened) = opened(s, here) else {
        tx.cancel_wake(CHECK_WAKE);
        tx.cancel_wake(REMOVE_WAKE);
        return false;
    };
    let visible = opened.shows_folders() && shown(s, opened);
    let now = crate::gate::now(s);
    let (check_was, check_now) =
        opened
            .folder_feedback
            .check
            .as_ref()
            .map_or((Waiting::Ready, Waiting::Ready), |face| {
                let pending = visible
                    && match &face.subject {
                        Again::List => {
                            matches!(opened.folders.listing, Reading::Queued | Reading::InFlight)
                        }
                        Again::Refresh(_) => {
                            opened.folders.refresh().is_some()
                                && opened.folders.refresh_unread().is_none()
                        }
                        Again::Start => {
                            check(s, opened).is_some_and(|(_, check)| check == StartCheck::Pending)
                        }
                    };
                (
                    face.wait,
                    if pending {
                        face.wait.advance(now)
                    } else {
                        Waiting::Ready
                    },
                )
            });
    let (remove_was, remove_now) =
        opened
            .folder_feedback
            .removal
            .as_ref()
            .map_or((Waiting::Ready, Waiting::Ready), |face| {
                let pending = visible
                    && opened
                        .folders
                        .removing()
                        .is_some_and(|removal| removal.root == face.root);
                (
                    face.wait,
                    if pending {
                        face.wait.advance(now)
                    } else {
                        Waiting::Ready
                    },
                )
            });
    check_now.wake(now, CHECK_WAKE, tx);
    remove_now.wake(now, REMOVE_WAKE, tx);
    if check_now == check_was && remove_now == remove_was {
        return false;
    }
    let feedback = &mut opened_mut(s, here).unwrap().folder_feedback;
    if let Some(face) = &mut feedback.check {
        face.wait = check_now;
    }
    if !check_now.busy() {
        feedback.check = None;
    }
    if let Some(face) = &mut feedback.removal {
        face.wait = remove_now;
    }
    if !remove_now.busy() {
        feedback.removal = None;
    }
    true
}

/// Whether the Folders row shows the holder's folders: for an Alfonso a
/// paired computer holds, unless that computer leaves folder changes out,
/// when the row keeps saying where they are made.
pub(in crate::dialog::details) fn shown(s: &App, opened: &Opened) -> bool {
    matches!(s.data.shown_source(opened.agent()), ShownSource::Paired(_))
        && !matches!(
            remote::control(s, opened, Action::Remove, &Subject::default()),
            Some(Control::There(_))
        )
}

/// The project the dialog shows, while the Alfonso still belongs to it.
fn project<'a>(s: &App, opened: &'a Opened) -> Option<&'a str> {
    let id = opened.original.project_id.as_deref()?;
    (s.agent(opened.agent())?.project_id.as_deref() == Some(id)).then_some(id)
}

/// The Alfonso's starting path as the holder's details gave it. The details
/// are dropped whenever the Alfonso is read through another connection, so
/// what is held was read through this one.
fn working<'a>(s: &'a App, agent: &str) -> Working<'a> {
    let details = &s.data.details;
    if details.failed.contains_key(agent) {
        return Working::Failed;
    }
    match details.by_agent.get(agent) {
        None => Working::Unread,
        Some(read) => Working::Read {
            project: read.project.as_ref().map(|project| project.id.as_str()),
            path: read.working_root.as_deref(),
        },
    }
}

/// The holder's folders of the project, once its list was read.
fn roots<'a>(opened: &'a Opened, project: &str) -> Option<&'a [String]> {
    if !opened.folders.listed_there() {
        return None;
    }
    opened.folders.project(project)?.roots.as_deref()
}

/// What a resolution of the starting path is asked for now, as the dialog
/// shows it: none until the list and an absolute starting path of the same
/// project are read.
fn question<'a>(s: &'a App, opened: &'a Opened) -> Option<Question<'a>> {
    let ShownSource::Paired(holder) = s.data.shown_source(opened.agent()) else {
        return None;
    };
    let project = project(s, opened)?;
    let roots = roots(opened, project)?;
    let working = working(s, opened.agent()).path(project)?;
    Some(Question {
        binding: holder.agent_binding,
        project,
        working,
        roots,
    })
}

/// The holder's folders and what is known of the ones the start depends
/// on, once the list was read.
fn check<'a>(s: &App, opened: &'a Opened) -> Option<(&'a [String], StartCheck)> {
    let project = project(s, opened)?;
    let roots = roots(opened, project)?;
    let resolution = question(s, opened).and_then(|question| opened.folders.resolution(&question));
    let check = StartCheck::of(roots, project, working(s, opened.agent()), resolution);
    Some((roots, check))
}

/// Whether the reads show that the start doesn't depend on the listed
/// folder `root`.
fn reads_allow(s: &App, opened: &Opened, root: &str) -> bool {
    check(s, opened).is_some_and(|(roots, check)| check.removable(roots, root))
}

/// What Remove on the listed folder `root` shows; the same answer decides
/// a press.
fn row_control(s: &App, opened: &Opened, root: &str) -> Option<Control> {
    control_of(s, opened, root, reads_allow(s, opened, root))
}

/// The same, given whether the reads allow removing `root`, as a draw that
/// checked them once for every row passes it.
fn control_of(s: &App, opened: &Opened, root: &str, reads_allow: bool) -> Option<Control> {
    let subject = Subject {
        reads: Reads {
            removable_root: opened.folders.available_there() && reads_allow,
            ..Reads::default()
        },
        root: Some(root),
        ..Subject::default()
    };
    remote::control(s, opened, Action::Remove, &subject)
}

/// The one Check again the row offers, when it offers one: under a list
/// that couldn't be read, here or after a removal, or under a starting
/// folder that couldn't be verified.
enum Again {
    List,
    Refresh(ComputerLink),
    Start,
}

impl Again {
    fn of(s: &App, opened: &Opened) -> Option<Self> {
        let folders = &opened.folders;
        if let Some(at) = folders.refresh_unread() {
            return Some(Self::Refresh(at.clone()));
        }
        // A list that failed, or that leaves the project out.
        let unlisted = match folders.listing {
            Reading::Failed => true,
            Reading::Read(_) => project(s, opened).is_some_and(|id| roots(opened, id).is_none()),
            Reading::Queued | Reading::InFlight => false,
        };
        if folders.listed_there() && folders.refresh().is_none() && unlisted {
            return Some(Self::List);
        }
        let unverified = folders.refresh().is_none()
            && check(s, opened).is_some_and(|(_, check)| check == StartCheck::Unverified);
        unverified.then_some(Self::Start)
    }

    fn enabled(&self, s: &App, opened: &Opened) -> bool {
        let (check, origin) = match self {
            Self::List => (Check::Folders, None),
            Self::Refresh(at) => (Check::FolderRefresh, Some(at)),
            Self::Start => (Check::Resolve, None),
        };
        let subject = Subject {
            origin,
            ..Subject::default()
        };
        remote::control(s, opened, Action::CheckAgain(check), &subject)
            == Some(Control::Button { enabled: true })
    }
}

fn check_again(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(again) = opened(s, which).and_then(|opened| {
        let again = Again::of(s, opened)?;
        again.enabled(s, opened).then_some(again)
    }) else {
        return;
    };
    let before = known(s, opened(s, which).unwrap())
        .map(|known| (known.name.to_owned(), known.roots.to_vec(), known.check));
    let now = crate::gate::now(s);
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let started = match &again {
        Again::List => opened.folders.read_again(),
        Again::Refresh(_) => opened.folders.refresh_again(),
        Again::Start => {
            // The starting path and its resolution are both read again.
            opened.folders.resolve_again();
            true
        }
    };
    if started {
        let wait = Waiting::start(now);
        wait.wake(now, CHECK_WAKE, tx);
        opened.folder_feedback.check = Some(CheckFace {
            subject: again,
            known: before,
            wait,
        });
        if matches!(
            &opened.folder_feedback.check,
            Some(CheckFace {
                subject: Again::Start,
                ..
            })
        ) {
            ShownBy::quiet(&mut s.data.details).forget(&agent);
        }
        tx.instant();
    }
}

/// The Up and Down keys' stops in the row: each drawn Remove, Add, and
/// Check again when it is drawn.
pub(in crate::dialog::details) fn keys(s: &App, opened: &Opened) -> Vec<String> {
    let Some((roots, check)) = check(s, opened) else {
        return Again::of(s, opened)
            .map(|_| vec![AGAIN.to_owned()])
            .unwrap_or_default();
    };
    check
        .rows(roots)
        .filter(|folder| !folder.starts())
        .map(|folder| remove_key(folder.path))
        .chain(
            (browse::opener(s, opened) == Some(Control::Button { enabled: true }))
                .then(|| browse::OPEN.to_owned()),
        )
        .chain(Again::of(s, opened).map(|_| AGAIN.to_owned()))
        .collect()
}

/// The paired holder whose folders the row shows, while its own link is
/// there to read them over.
fn holder_pair(s: &App, agent: &str) -> Option<Pair> {
    let ShownSource::Paired(holder) = s.data.shown_source(agent) else {
        return None;
    };
    Shown::peek(&s.data.computer_bindings).get(&holder.fingerprint)?;
    Some(holder.pair())
}

/// What the holder shares now of `op`.
fn offered(s: &App, agent: &str, op: Op) -> bool {
    remote::holder_offer(s, &s.data.shown_source(agent), op) == Offer::Shared
}

/// The reads of the paired holder that the row needs now.
#[derive(Default)]
pub(in crate::dialog::details) struct Due {
    list: Option<Vec<Proof>>,
    resolve: Option<there::Asked>,
    refresh: Option<(ComputerLink, Vec<Proof>)>,
}

impl Due {
    pub(in crate::dialog::details) fn any(&self) -> bool {
        self.list.is_some() || self.resolve.is_some() || self.refresh.is_some()
    }
}

/// The removals of folders of `project` on `pair` whose answers were lost,
/// each with what a list read now must show to settle it.
fn proofs(s: &App, pair: &Pair, project: &str) -> Vec<Proof> {
    let actions = Shown::peek(&s.data.details_actions);
    actions
        .in_flight
        .unresolved()
        .filter(|(key, _)| {
            matches!(key, ConflictKey::Root { holder, project: held, .. }
                if holder == pair && held == project)
        })
        .filter_map(|(key, attempt)| Proof::of(actions, key.clone(), attempt))
        .collect()
}

/// What the row reads of the paired holder now: its list, once it shares
/// it; the resolution of the starting path, once the list and that path are
/// read; and the list again where a removal went, once it came back.
pub(in crate::dialog::details) fn reads_due(s: &App, opened: &Opened) -> Due {
    if !shown(s, opened) {
        return Due::default();
    }
    let Some(project) = project(s, opened) else {
        return Due::default();
    };
    let agent = opened.agent();
    let folders = &opened.folders;
    let mut due = Due::default();
    if let Some(refresh) = folders.refresh() {
        if !refresh.reading && folders.refresh_unread().is_none() {
            let proofs = proofs(s, &refresh.at.pair, project);
            due.refresh = Some((refresh.at.clone(), proofs));
        }
        return due;
    }
    let unread = !folders.listed_there() || folders.listing == Reading::Queued;
    if unread
        && offered(s, agent, Op::ProjectsEnumerate)
        && let Some(pair) = holder_pair(s, agent)
    {
        due.list = Some(proofs(s, &pair, project));
    }
    if let Some(question) = question(s, opened)
        && folders.resolution(&question).is_none()
        && offered(s, agent, Op::ProjectResolve)
    {
        due.resolve = Some(question.to_asked());
    }
    due
}

/// Starts the reads `due`, each pushed onto `calls` for the page visit
/// `phase`.
pub(in crate::dialog::details) fn begin_reads(
    opened: &mut Opened,
    due: Due,
    calls: &mut Vec<(Call, usize)>,
    phase: usize,
) {
    let folders = &mut opened.folders;
    if let Some(proofs) = due.list
        && folders.start_reading_there()
    {
        calls.push((
            Call::FolderRead(projects::enumerate(), At::Holder, FolderAsk::List(proofs)),
            phase,
        ));
    }
    if let Some(asked) = due.resolve {
        let resolve = projects::resolve(&asked.working);
        if let Some(request) = folders.start_resolving(asked) {
            let ask = FolderAsk::Resolve(request);
            calls.push((Call::FolderRead(resolve, At::Holder, ask), phase));
        }
    }
    if let Some((at, proofs)) = due.refresh
        && folders.start_refresh()
    {
        calls.push((
            Call::FolderRead(
                projects::enumerate(),
                At::Origin(at),
                FolderAsk::List(proofs),
            ),
            phase,
        ));
    }
}

/// A paired computer's list of folders, read where `at` says. One that
/// lists the project settles each removal of its folders whose answer was
/// lost, while the read was asked after that removal's last sending; one
/// that leaves the project out settles nothing. The list replaces the one
/// shown only while the dialog still shows the computer it was read from.
pub(in crate::dialog::details) fn listed(
    s: &mut App,
    which: WindowId,
    at: At,
    proofs: Vec<Proof>,
    result: Result<projects::Listing, ()>,
) -> bool {
    if let Ok(list) = &result {
        let settled: Vec<&Proof> = proofs
            .iter()
            .filter(|proof| match &proof.key {
                ConflictKey::Root { project, .. } => list.project(project).is_some(),
                ConflictKey::Agent { .. } => false,
            })
            .collect();
        if !settled.is_empty() {
            Shown::apply(&mut s.data.details_actions, |held| {
                let current: Vec<&&Proof> =
                    settled.iter().filter(|proof| proof.current(held)).collect();
                for proof in &current {
                    proof.settle(held);
                }
                !current.is_empty()
            });
        }
    }
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let folders = &mut opened.folders;
    match at {
        At::Holder if folders.listed_there() && folders.listing == Reading::InFlight => {
            folders.listing.finish(result);
        }
        At::Origin(link) if folders.refresh().is_some_and(|refresh| refresh.at == link) => {
            folders.finish_refresh(result);
        }
        _ => return false,
    }
    true
}

/// The holder's answer to the resolution request numbered `request`, which
/// lands only while that request is the one on its way.
pub(in crate::dialog::details) fn resolved(
    opened: &mut Opened,
    request: u64,
    result: Result<projects::Resolution, ()>,
) -> bool {
    opened.folders.finish_resolving(request, result)
}

/// How a removal pressed in the window `which` ended, while the dialog
/// still shows the holder and project it was pressed for.
pub(in crate::dialog::details) fn changed(s: &mut App, which: WindowId, changed: Changed) -> bool {
    if !remote::accepts(s, which, &changed.review) {
        return false;
    }
    let Some(opened) = opened_mut(s, which) else {
        return false;
    };
    let folders = &mut opened.folders;
    let attempt = changed.attempt.as_str();
    match changed.outcome {
        Outcome::Done(Done::RootRemoved(_)) => folders.removal_answered(attempt, false),
        // An answer lost or unreadable may still have removed the folder:
        // the list read again says, and nothing is sent again by itself.
        Outcome::Done(_) | Outcome::Uncertain => folders.removal_answered(attempt, true),
        Outcome::Refused(refusal) => folders.removal_refused(attempt, &refusal),
        Outcome::Unsent(_) => folders.removal_unsent(attempt),
    }
}

/// How long a removal may take: the holder may ask the person here to
/// confirm it first, which can take up to 270 seconds.
fn paired_options() -> CallOptions {
    alfonso_core::wire::operation_options(Op::ProjectRemoveRoot, call_options(), None)
}

/// Whether the removal on its way from the dialog `review` was made on
/// still removes a folder the start doesn't depend on, as the reads show
/// now: the last check before it is sent.
fn removal_holds(s: &App, review: &Review<WindowId>) -> bool {
    opened(s, review.window).is_some_and(|opened| {
        opened
            .folders
            .removing()
            .is_some_and(|removal| reads_allow(s, opened, &removal.root))
    })
}

/// A press covers only the folder and computer the dialog showed. Check
/// them again before asking that computer to remove the folder, once.
fn remove(s: &mut App, tx: &mut Tx, root: &str, drawn: &Review<WindowId>) {
    let which = s.windows.id_of(tx.window_key());
    let ShownSource::Paired(holder) = &drawn.source else {
        return;
    };
    let Some(project) = drawn.project.clone() else {
        return;
    };
    let pair = holder.pair();
    let Some(key) = Action::Remove.conflict_key(&pair, &drawn.agent, Some((&project, root))) else {
        return;
    };
    let write = projects::Write::remove_root(&project, root);
    let control = remove_key(root);
    let press = s.press_kind(&control, tx);
    let Some(pressed) = remote::press(
        s,
        which,
        &control,
        drawn,
        Action::Remove,
        None,
        |s, opened| row_control(s, opened, root),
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
    let wait = Waiting::start(now);
    wait.wake(now, REMOVE_WAKE, tx);
    opened.folder_feedback.removal = Some(RemoveFace {
        root: root.to_owned(),
        notice: opened
            .folders
            .notice()
            .map(|note| (note.into_owned(), opened.folders.refused())),
        wait,
    });
    opened.folders.start_removal(Removal {
        root: root.to_owned(),
        at,
        attempt: attempt.clone(),
    });
    let change = Change {
        pressed,
        destination: Destination::Holder,
        op: Op::ProjectRemoveRoot,
        params: write.request().params().clone(),
        options: paired_options(),
        key,
        attempt,
        reads: removal_holds,
    };
    send(s, Call::Change(Box::new(change)), tx);
}

/// Remove on the listed folder `root` pressed as the row's button presses
/// it, drawn as `drawn`, for a test.
#[cfg(test)]
pub(crate) fn press_remove(s: &mut App, tx: &mut Tx, root: &str, drawn: &Review<WindowId>) {
    remove(s, tx, root, drawn);
}

/// The number of the resolution request the details in `which` hold now,
/// for a test.
#[cfg(test)]
pub(crate) fn resolve_request(s: &App, which: WindowId) -> Option<u64> {
    opened(s, which)?.folders.resolve_request()
}

/// The holder's folders as far as they are known.
struct Known<'a> {
    name: &'a str,
    roots: &'a [String],
    check: StartCheck,
}

/// What stands in for the folders while they aren't known, and whether that
/// comes with Check again.
fn known<'a>(s: &App, opened: &'a Opened) -> Result<Known<'a>, (&'static str, bool)> {
    if let Some(face) = &opened.folder_feedback.check {
        return face
            .known
            .as_ref()
            .map(|(name, roots, check)| Known {
                name,
                roots,
                check: check.clone(),
            })
            .map_err(|why| *why);
    }
    let Some(project) = project(s, opened) else {
        let notice = if opened.original.project_id.is_none() {
            rules::NO_PROJECT
        } else {
            rules::FAILED
        };
        return Err((notice, false));
    };
    let folders = &opened.folders;
    let listed = folders
        .listed_there()
        .then(|| folders.project(project))
        .flatten();
    let Some(listed) = listed else {
        return Err(match folders.listing {
            Reading::Failed | Reading::Read(_) if folders.listed_there() => (rules::FAILED, true),
            _ => (rules::READING, false),
        });
    };
    let (roots, check) = check(s, opened).ok_or((rules::FAILED, true))?;
    Ok(Known {
        name: &listed.name,
        roots,
        check,
    })
}

pub(in crate::dialog::details) fn count(s: &App, opened: &Opened) -> Option<usize> {
    known(s, opened).ok().map(|known| known.roots.len())
}

/// Check again, while the row offers it.
fn again_control(s: &App, opened: &Opened, tab: i32) -> Option<El> {
    let wait = opened
        .folder_feedback
        .check
        .as_ref()
        .map(|face| face.wait)
        .unwrap_or_default();
    let enabled = if wait.busy() {
        false
    } else {
        Again::of(s, opened)?.enabled(s, opened)
    };
    Some(
        draw::feedback_action(
            s,
            AGAIN,
            (
                alfonso_core::panes::details_dialog::CHECK_AGAIN,
                "Checking…",
            ),
            Weight::Plain,
            enabled,
            wait,
            check_again,
        )
        .control
        .tab_index(tab),
    )
}

/// Add folder…, once the holder's folders are known.
pub(in crate::dialog::details) fn add_control(s: &App, opened: &Opened, tab: i32) -> Option<El> {
    known(s, opened).ok()?;
    let can_open = browse::opener(s, opened) == Some(Control::Button { enabled: true });
    let add = draw::button(
        s,
        browse::OPEN,
        there::ADD,
        Weight::Plain,
        can_open,
        browse::open,
    )
    .control
    .tab_index(tab);
    Some(match browse::why_not(s, opened) {
        Some(why) => add.description(why),
        None => add,
    })
}

/// Whether Remove can act on each of the listed folders, in their order. A
/// press looks up one path; a draw already has the rows and needn't search
/// the list again for each.
fn removable(s: &App, opened: &Opened, known: &Known<'_>) -> Vec<bool> {
    known
        .check
        .rows(known.roots)
        .map(|folder| {
            control_of(s, opened, folder.path, folder.can_remove())
                == Some(Control::Button { enabled: true })
        })
        .collect()
}

/// What the last removal or addition came to, and that the starting folder
/// couldn't be verified.
fn notices(s: &App, opened: &Opened, check: &StartCheck) -> Vec<El> {
    let p = &s.palette;
    let folders = &opened.folders;
    let waiting = opened.folder_feedback.removal.as_ref();
    let notice = match waiting {
        Some(face) => face.notice.clone(),
        None => folders
            .notice()
            .map(|note| (note.into_owned(), folders.refused())),
    }
    .map(|(notice, refused)| {
        let ink = if refused { p.danger } else { p.ink_3 };
        draw::wrap(notice, 12., ink)
            .key("details-folder-notice")
            .opacity(if waiting.is_some() { 0.55 } else { 1. })
    });
    let start = (folders.refresh().is_none() && *check == StartCheck::Unverified)
        .then(|| draw::wrap(there::UNVERIFIED, 12., p.ink_3).key("details-folder-start"));
    notice.into_iter().chain(start).collect()
}

/// The cards of the Folders page for an Alfonso a paired computer holds.
pub(in crate::dialog::details) fn cards(s: &InWindow, opened: &Opened, tab: i32) -> Vec<El> {
    let again = again_control(s, opened, tab);
    let known = match known(s, opened) {
        Ok(known) => known,
        Err((notice, checks)) => {
            let dim = opened.folder_feedback.check.is_some();
            return vec![super::said_dimmed(s, notice, again.filter(|_| checks), dim)];
        }
    };
    let drawn = remote::review(s, s.id());
    let enabled = removable(s, opened, &known);
    let list = if known.roots.is_empty() {
        said(s, rules::EMPTY, None)
    } else if known.roots.len() > 8 {
        card(s).key("details-folders-row").child(folder_list(
            known.roots,
            known.check.clone(),
            enabled,
            known.name,
            drawn,
            tab,
            opened.folder_feedback.removal.clone(),
        ))
    } else {
        listed_card(
            s,
            known
                .check
                .rows(known.roots)
                .enumerate()
                .map(|(index, folder)| {
                    let remove = remove_button(
                        &folder,
                        enabled[index],
                        drawn.clone(),
                        opened.folder_feedback.removal.as_ref(),
                    );
                    folder_card(s, folder, known.name, remove, tab)
                }),
        )
        .key("details-folders-row")
    };
    [list]
        .into_iter()
        .chain(notices(s, opened, &known.check))
        .chain(again.map(|again| row().child(again)))
        .collect()
}

/// Remove on a row that draws one: every row but the start's.
fn remove_button(
    folder: &rules::Folder<'_>,
    enabled: bool,
    drawn: Option<Review<WindowId>>,
    face: Option<&RemoveFace>,
) -> Option<RemoveButton> {
    if folder.starts() {
        return None;
    }
    let root = folder.path.to_owned();
    let press: Press = Box::new(move |s, tx| {
        if let Some(drawn) = &drawn {
            remove(s, tx, &root, drawn);
        }
    });
    let wait = face
        .filter(|face| face.root == folder.path)
        .map(|face| face.wait)
        .unwrap_or_default();
    Some((enabled && folder.can_remove(), wait, press))
}

/// A long list of the holder's folders, of which only the rows in sight
/// are built.
fn folder_list(
    roots: &[String],
    check: StartCheck,
    enabled: Vec<bool>,
    name: &str,
    drawn: Option<Review<WindowId>>,
    tab: i32,
    face: Option<RemoveFace>,
) -> El {
    let roots: Rc<[String]> = Rc::from(roots);
    let keys = Rc::clone(&roots);
    let name = name.to_owned();
    col()
        .key("details-folders-list")
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            roots.len(),
            LONG_ROW,
            move |_: &App, i| keys[i].clone().into(),
            move |s: &App, i| {
                let folder = check.row(&roots, i);
                let remove = remove_button(&folder, enabled[i], drawn.clone(), face.as_ref());
                col()
                    .w_full()
                    .h(LONG_ROW)
                    .center_y()
                    .child(long_folder(s, folder, &name, remove, tab))
            },
        )
}
