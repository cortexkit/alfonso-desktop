//! The project folders on the computer that runs this Alfonso. That
//! computer resolves the starting path. Core's `details_dialog::folders::remote`
//! uses the answer to protect every folder the start depends on. A press
//! can remove a different folder from the project, and Add folder… opens
//! the picker of that computer's own folders (`browse.rs`), whose one Add
//! adds the folder it shows.

use std::rc::Rc;
use std::time::Duration;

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
use super::super::{Call, Opened, Reading, browse, draw, opened, opened_mut, send};
use super::{Press, RemoveButton, folder_row, remove_key};
use crate::dialog::Weight;
use crate::shown::{Shown, ShownBy};
use crate::source::agent_dialogs::details::FolderAsk;
use crate::source::agent_dialogs::details::change::{Change, Changed, Destination, Proof};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{S8, S12, S16};

/// Check again under a list, or a starting folder, that couldn't be read.
const AGAIN: &str = "details-folder-again";
/// How far the dialog's rows stand in from its sides, as this computer's
/// own Folders row does.
const ROW_INSET: f32 = 20.;
/// The height of each row of a long list, as on this computer's own.
const LONG_ROW: f32 = 40.;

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
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let again = match again {
        Again::List => opened.folders.read_again(),
        Again::Refresh(_) => opened.folders.refresh_again(),
        Again::Start => {
            // The starting path and its resolution are both read again.
            opened.folders.resolve_again();
            ShownBy::quiet(&mut s.data.details).forget(&agent);
            true
        }
    };
    if again {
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
    CallOptions {
        timeout: Duration::from_secs(300),
        ..call_options()
    }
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
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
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

/// The row of the holder's folders.
pub(in crate::dialog::details) fn section(s: &InWindow, opened: &Opened, tab: i32) -> El {
    let p = &s.palette;
    let base = || {
        row()
            .key("details-folders-row")
            .w_full()
            .min_w(0.)
            .gap(S16)
            .px(ROW_INSET)
            .py(S12)
            .child(draw::caption(s, rules::LABEL))
    };
    let again = Again::of(s, opened).map(|again| {
        let enabled = again.enabled(s, opened);
        draw::button(
            s,
            AGAIN,
            alfonso_core::panes::details_dialog::CHECK_AGAIN,
            Weight::Plain,
            enabled,
            check_again,
        )
        .control
        .tab_index(tab)
    });
    let placeholder = |notice, again: Option<El>| {
        base().child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S8)
                .child(draw::wrap(notice, 12., p.ink_3))
                .children(again.map(|again| row().child(again))),
        )
    };
    let Some(project) = project(s, opened) else {
        return placeholder(
            if opened.original.project_id.is_none() {
                rules::NO_PROJECT
            } else {
                rules::FAILED
            },
            None,
        );
    };
    let folders = &opened.folders;
    let listed = folders
        .listed_there()
        .then(|| folders.project(project))
        .flatten();
    let Some(listed) = listed else {
        return match folders.listing {
            Reading::Failed if folders.listed_there() => placeholder(rules::FAILED, again),
            Reading::Read(_) if folders.listed_there() => placeholder(rules::FAILED, again),
            _ => placeholder(rules::READING, None),
        };
    };
    let Some((roots, check)) = check(s, opened) else {
        return placeholder(rules::FAILED, again);
    };
    let mut list = col().min_w(0.).grow(1.).shrink().gap(S8);
    if roots.is_empty() {
        list = list.child(draw::wrap(rules::EMPTY, 12., p.ink_3));
    }
    let drawn = remote::review(s, s.id());
    // A press looks up one path. A draw already has the rows in order and
    // needn't search the list again for each one.
    let enabled: Vec<bool> = check
        .rows(roots)
        .map(|folder| {
            control_of(s, opened, folder.path, folder.can_remove())
                == Some(Control::Button { enabled: true })
        })
        .collect();
    list = if roots.len() > 8 {
        list.child(folder_list(
            roots,
            check.clone(),
            enabled,
            &listed.name,
            drawn,
            tab,
        ))
    } else {
        list.children(check.rows(roots).enumerate().map(|(index, folder)| {
            let remove = remove_button(&folder, enabled[index], drawn.clone());
            folder_row(s, folder, &listed.name, remove, tab)
        }))
    };
    let can_open = browse::opener(s, opened) == Some(Control::Button { enabled: true });
    let mut add = draw::button(
        s,
        browse::OPEN,
        there::ADD,
        Weight::Plain,
        can_open,
        browse::open,
    )
    .control
    .tab_index(tab);
    if let Some(why) = browse::why_not(s, opened) {
        add = add.description(why);
    }
    list = list.child(row().child(add));
    let notice = folders.notice().map(|notice| {
        let ink = if folders.refused() { p.danger } else { p.ink_3 };
        draw::wrap(notice, 12., ink).key("details-folder-notice")
    });
    list = list.children(notice);
    if folders.refresh().is_none() && check == StartCheck::Unverified {
        list = list.child(draw::wrap(there::UNVERIFIED, 12., p.ink_3).key("details-folder-start"));
    }
    list = list.children(again.map(|again| row().child(again)));
    base().child(list)
}

/// Remove on a row that draws one: every row but the start's.
fn remove_button(
    folder: &rules::Folder<'_>,
    enabled: bool,
    drawn: Option<Review<WindowId>>,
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
    Some((enabled && folder.can_remove(), press))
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
                let remove = remove_button(&folder, enabled[i], drawn.clone());
                col()
                    .w_full()
                    .h(LONG_ROW)
                    .center_y()
                    .child(folder_row(s, folder, &name, remove, tab))
            },
        )
}
