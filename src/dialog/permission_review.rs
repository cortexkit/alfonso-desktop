//! The review that Revoke… opens on a permission shared across computers:
//! one grant the person approved for several of their computers at once.
//! It names who holds the permission, what it covers and which computers
//! lose it, starts on every computer, and offers this computer alone where
//! the list allows it. Opening it, choosing a scope and its permission
//! changing under it send nothing and ask nothing of the input gate. Only
//! the red button's own press can send the removal, once, and only while
//! everything the review showed still holds.
//!
//! One window at most holds a live review of a given module's permission
//! ([`Held::Permission`]): opening it from another window brings that one
//! forward, and the review never moves between windows, so its press is
//! always the press of the window that drew it. Once anything it showed
//! changes, the review says so and can only close; it then holds nothing,
//! so another window may review the row that took its place.

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::computer_labels::Machines;
use alfonso_core::model::Model;
use alfonso_core::panes::permissions::elsewhere::{Reach, There};
use alfonso_core::panes::permissions::{self as rules, Removals, Review, review_of};
use alfonso_core::wire::permissions::{Grant, Identity, Permissions, RemovalScope};
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, col, el, row, text};

use super::details::{self, PermissionsPress, window};
use super::one_holder::{By, Held};
use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::panes::permissions::{elsewhere, named_agent};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::permission_reads::paired::{removal_link, still_listed};
use crate::source::screen_reader::{self, Target};
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{META, PAGE, RADIUS_CARD, S2, S4, S6, S8, S12, S16, S24, TEXT, TITLE};
use crate::ui::tick::{level_with, round_mark};
use crate::views::Component;

/// Cancel, which closes the review and sends nothing.
pub(crate) const CANCEL: &str = "permission-review-cancel";
/// Close, the only button of a review whose permission changed.
pub(crate) const CLOSE: &str = "permission-review-close";

/// The review's width: room for Cancel, the note that the person is asked,
/// and the red button on one line.
const WIDTH: f32 = 500.;
/// The marks beside the review's notes.
const MARK: f32 = 14.;

/// Counts the reviews opened this session, so each opening has a number no
/// other has had: a press drawn for one review never acts on another.
static OPENINGS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_opening() -> u64 {
    OPENINGS.fetch_add(1, Ordering::Relaxed)
}

/// The red button of the review numbered `serial`, as drawn for its scope
/// change numbered `page`. A press begun before the scope changed, or on
/// another review, lands on no element of this name.
pub(crate) fn revoke_key(serial: u64, page: u64) -> String {
    format!("permission-review-revoke-{serial}-{page}")
}

/// The choice of `scope` in the review.
pub(crate) fn choice_key(scope: RemovalScope) -> String {
    format!("permission-review-{}", scope.wire())
}

/// One review, in the window that opened it.
pub struct Opened {
    /// This opening's number among every review opened this session.
    serial: u64,
    /// The Permissions pane whose row opened the review. The review holds
    /// only while that pane still shows on the page it was opened on.
    pane: u64,
    /// The page the window showed when the review opened.
    view: String,
    details: Option<PermissionsPress>,
    /// The paired computer whose list the permission was reviewed in, by its
    /// machine id; none for this computer's.
    machine: Option<String>,
    /// The permission reviewed.
    identity: Identity,
    /// What the review read when it opened, with the wider scope if offered.
    initial: Review,
    /// What it read for this computer alone, when offered as an alternative.
    local: Option<Review>,
    /// The scope chosen now.
    scope: RemovalScope,
    /// How many times the scope was changed, so a press drawn before a
    /// change, even a change away and back, never acts after it.
    page: u64,
    /// The connection the review was opened on: a drop or a return since
    /// changes what a press would go out on.
    link: OverLink,
    /// The paired computer that starts the removal on all computers, where
    /// this one can't and only it does.
    through: Option<Through>,
    /// Something the review showed changed: it says so and can only close.
    invalidated: bool,
}

/// A details page holds the same review as the Permissions place, without
/// opening a second dialog over the Fonso.
pub(crate) enum Inside {
    Shared(Box<Opened>),
    Note(Box<crate::panes::permissions::removal_note::Opened>),
}

impl Inside {
    pub(crate) fn held(&self) -> Option<Held> {
        match self {
            Self::Shared(opened) => opened.held(),
            Self::Note(opened) => opened.held(),
        }
    }

    pub(crate) fn shared(&self) -> Option<&Opened> {
        if let Self::Shared(opened) = self {
            Some(opened)
        } else {
            None
        }
    }

    pub(crate) fn shared_mut(&mut self) -> Option<&mut Opened> {
        if let Self::Shared(opened) = self {
            Some(opened)
        } else {
            None
        }
    }

    fn stale(&self, s: &App, owner: WindowId) -> bool {
        match self {
            Self::Shared(opened) => !opened.invalidated && !holds(s, owner, opened),
            Self::Note(opened) => opened.stale(s, owner),
        }
    }

    fn invalidate(&mut self) {
        match self {
            Self::Shared(opened) => opened.invalidated = true,
            Self::Note(opened) => opened.invalidate(),
        }
    }
}

pub(crate) fn close_sent(s: &mut App, tx: &mut Tx) {
    if !details::return_from_permission_review(s, tx, true) {
        super::close_now(s, tx);
    }
}

impl Opened {
    /// Whether the person chose other computers than the review proposed.
    pub(super) fn holds_changes(&self) -> bool {
        !self.invalidated && self.scope != self.initial.scope
    }
}

/// The way of a removal on all computers through a paired one: its machine
/// id, its own row of the permission and the link it goes over.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Through {
    machine: String,
    row: Grant,
    link: (String, u64),
}

/// The computer through which `identity`, a permission of this computer's
/// list, can be removed on all computers now; none where this computer starts
/// that itself, or where the row comes from another computer's list.
fn through_now(s: &App, machine: Option<&str>, identity: &Identity) -> Option<Through> {
    if machine.is_some() {
        return None;
    }
    let grant = listed(&s.data.permissions, identity)?;
    let removals = &s.data.permission_removals;
    let revoke_all = s.data.module_names.permissions_revoke_all();
    if rules::scopes(&s.data.permissions, removals, grant, revoke_all)?.all_computers {
        return None;
    }
    let others = elsewhere::Others::of(s);
    let there = others.there();
    let (one, row) = rules::elsewhere::through(&there, grant)?;
    Some(Through {
        machine: one.machine.to_owned(),
        row: row.clone(),
        link: removal_link(&s.data, one.machine)?,
    })
}

impl Opened {
    /// What the review holds while it can still send: the module's
    /// permission by its provider id. A review whose permission changed
    /// holds nothing, so the row that replaced it can be reviewed in any
    /// window.
    pub(super) fn held(&self) -> Option<Held> {
        (!self.invalidated).then(|| Held::Permission {
            machine: self.machine.clone(),
            module: self.identity.module.clone(),
            id: self.identity.id.clone(),
        })
    }

    /// The pane the keyboard goes back to when the review closes.
    pub(super) fn pane(&self) -> u64 {
        self.pane
    }

    /// The review for the scope chosen now.
    fn review(&self) -> &Review {
        match (self.scope, &self.local) {
            (RemovalScope::ThisComputer, Some(local)) => local,
            _ => &self.initial,
        }
    }
}

/// The listed row of `identity`, its initial review, and any alternative.
/// None when a removal is no longer offered.
fn reviews_now(
    s: &App,
    machine: Option<&str>,
    identity: &Identity,
    in_details: bool,
) -> Option<(Grant, Review, Option<Review>)> {
    if let Some(machine) = machine {
        return elsewhere::with_source(s, machine, in_details, |one| {
            reviews_there(
                one,
                &s.model,
                &s.data.machines(),
                s.fleet_model().now,
                identity,
            )
        });
    }
    let (held, removals) = (&s.data.permissions, &s.data.permission_removals);
    reviews_in(
        held,
        removals,
        &s.model,
        &s.data.machines(),
        s.fleet_model().now,
        identity,
        (
            s.data.module_names.permissions_revoke_all(),
            through_now(s, None, identity).is_some(),
        ),
    )
    .map(|(grant, initial, local)| (grant.clone(), initial, local))
}

/// [`reviews_now`] for a permission of the paired computer `one`, where the
/// choice of one computer alone is `one` itself.
fn reviews_there(
    one: &There<'_>,
    model: &Model,
    called: &Machines<'_>,
    now: i64,
    identity: &Identity,
) -> Option<(Grant, Review, Option<Review>)> {
    if one.reach != Reach::Ready {
        return None;
    }
    let grant = listed(one.held, identity)?;
    if grant.expires_at.is_some_and(|at| at <= now) {
        return None;
    }
    let review = |scope| {
        rules::elsewhere::review(one, model, called, grant, scope)
            .filter(|review| review.confirm.is_some())
    };
    let local = review(RemovalScope::ThisComputer);
    let (initial, local) = match review(RemovalScope::AllComputers) {
        Some(all) => (all, local),
        None => (local?, None),
    };
    Some((grant.clone(), initial, local))
}

/// The connection a review was opened on: this computer's, by the count of
/// its drops and returns, or a paired computer's link.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OverLink {
    Here(u64),
    There((String, u64)),
}

impl OverLink {
    /// The one a removal of a permission of `machine` goes over now; none
    /// while none can go to a paired computer.
    fn now(data: &Data, machine: Option<&str>) -> Option<Self> {
        match machine {
            None => Some(Self::Here(data.permission_reads.link())),
            Some(machine) => removal_link(data, machine).map(Self::There),
        }
    }
}

/// The paired computer a removal for `scope` is sent to; none for this one.
fn sent_to<'a>(
    scope: RemovalScope,
    machine: Option<&'a str>,
    through: Option<&'a Through>,
) -> Option<&'a str> {
    match (scope, through) {
        (RemovalScope::AllComputers, Some(through)) => Some(&through.machine),
        _ => machine,
    }
}

/// The removal `review`'s press names to the input gate, with the paired
/// computer it is sent to.
fn operation(review: &Review, machine: Option<&str>) -> Option<alfonso_core::gate::Operation> {
    let operation = review.operation()?;
    Some(match machine {
        Some(machine) => rules::elsewhere::operation_on(machine, operation),
        None => operation,
    })
}

/// The row of `identity` on the page's list `held`, if it is there, also as
/// a module that can't be reached was last read.
fn listed<'a>(held: &'a Permissions, identity: &Identity) -> Option<&'a Grant> {
    held.inventory
        .as_ref()?
        .shown()
        .find(|grant| grant.identity().as_ref() == Some(identity))
}

/// [`reviews_now`] over the list `held` and the removals `removals`, the
/// model's names and the time `now`, without copying the row. The removal on
/// all computers goes by the service here where it takes one (`revoke_all`),
/// or `through` a paired computer.
fn reviews_in<'a>(
    held: &'a Permissions,
    removals: &Removals,
    model: &Model,
    called: &Machines<'_>,
    now: i64,
    identity: &Identity,
    (revoke_all, through): (bool, bool),
) -> Option<(&'a Grant, Review, Option<Review>)> {
    let grant = listed(held, identity)?;
    // A permission that ran out while reviewed has nothing left to remove.
    if grant.expires_at.is_some_and(|at| at <= now) {
        return None;
    }
    let review = |scope| {
        if through {
            rules::elsewhere::review_through(held, removals, model, called, grant, scope)
        } else {
            review_of(held, removals, model, called, grant, scope, revoke_all)
        }
        .filter(|review| review.confirm.is_some())
    };
    let local = review(RemovalScope::ThisComputer);
    match review(RemovalScope::AllComputers) {
        Some(all) => Some((grant, all, local)),
        None => Some((grant, local?, None)),
    }
}

/// Whether everything `opened`, in the window `window`, showed still holds:
/// the same connection, the pane that opened it on the same page, and the
/// same permission reading the same for each scope, which covers its
/// holder, what it is for and covers, the computers each scope names with
/// their names, and which scopes are offered. Times and answers the review
/// doesn't show change nothing here.
fn holds(s: &App, window: WindowId, opened: &Opened) -> bool {
    !opened.invalidated
        && OverLink::now(&s.data, opened.machine.as_deref()).as_ref() == Some(&opened.link)
        && opened.details.as_ref().map_or_else(
            || {
                s.view_of(window).id == opened.view
                    && s.shown_panes(window)
                        .contains(&(opened.pane, Component::Permissions))
            },
            |pressed| pressed.holds(s, window),
        )
        && through_now(s, opened.machine.as_deref(), &opened.identity) == opened.through
        && reviews_now(
            s,
            opened.machine.as_deref(),
            &opened.identity,
            opened.details.is_some(),
        )
        .is_some_and(|(_, initial, local)| initial == opened.initial && local == opened.local)
}

/// The review on top of the window `window`, if one is.
fn top(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::PermissionReview(opened) => Some(opened),
        Dialog::Details(opened) => details::permission_review(opened)?.shared(),
        _ => None,
    }
}

fn top_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::PermissionReview(opened) => Some(opened),
        Dialog::Details(opened) => details::permission_review_mut(opened)?.shared_mut(),
        _ => None,
    }
}

/// Opens the review of the shared permission `identity` from its row in
/// the pane `pane`, for the press or key `tx` handles. Another window
/// holding a live review of that module's permission is brought forward
/// instead, and nothing opens here; the review there stays where it is.
/// Nothing opens on a key's repeat, under another dialog or menu, or for a
/// row that offers no review now. Opening sends nothing and spends nothing
/// at the gate.
///
/// `machine` is the paired computer whose list the row comes from, or none
/// for this computer's.
pub(crate) fn open(
    s: &mut App,
    pane: u64,
    machine: Option<&str>,
    identity: &Identity,
    tx: &mut Tx,
) {
    open_from(s, pane, machine, identity, None, tx);
}

pub(crate) fn open_in_details(
    s: &mut App,
    machine: Option<&str>,
    identity: &Identity,
    pressed: PermissionsPress,
    tx: &mut Tx,
) {
    open_from(s, 0, machine, identity, Some(pressed), tx);
}

fn open_from(
    s: &mut App,
    pane: u64,
    machine: Option<&str>,
    identity: &Identity,
    details: Option<PermissionsPress>,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get(window);
    if details.as_ref().map_or(state.dialog.is_some(), |pressed| {
        !pressed.can_open(s, window)
    }) || state.menu.is_some()
    {
        return;
    }
    // A review elsewhere whose permission changed holds nothing, so settle
    // every review first.
    poll(s);
    let (Some((_, initial, local)), Some(link)) = (
        reviews_now(s, machine, identity, details.is_some()),
        OverLink::now(&s.data, machine),
    ) else {
        return;
    };
    let held = Held::Permission {
        machine: machine.map(str::to_owned),
        module: identity.module.clone(),
        id: identity.id.clone(),
    };
    if s.forward_to_holder(&held, tx) {
        return;
    }
    let opened = Opened {
        serial: next_opening(),
        pane,
        view: s.view_of(window).id.clone(),
        details,
        machine: machine.map(str::to_owned),
        identity: identity.clone(),
        scope: initial.scope,
        initial,
        local,
        page: 0,
        link,
        through: through_now(s, machine, identity),
        invalidated: false,
    };
    let prepare = |s: &mut App, opened: &Opened| {
        // A new review ends the sentence the row showed about its last send.
        if let Some(machine) = machine {
            s.reviewing_paired(machine, identity);
            return;
        }
        if let Some(through) = &opened.through
            && let Some(theirs) = through.row.identity()
        {
            s.reviewing_paired(&through.machine, &theirs);
        }
        Shown::apply(&mut s.data.permission_removals, |removals| {
            let said = removals.message(identity).is_some();
            removals.reviewing(identity);
            said
        });
    };
    if let Some(pressed) = opened.details.clone() {
        prepare(s, &opened);
        details::open_permission_review(s, &pressed, Inside::Shared(Box::new(opened)), tx);
        return;
    }
    // No other window holds it, so this opens here.
    let landed = s.open_held(&held, By::Press(tx), |s| {
        prepare(s, &opened);
        Some(Dialog::PermissionReview(Box::new(opened)))
    });
    if landed.is_some() {
        tx.instant();
    }
}

/// Marks every open review whose permission, or anything else it showed,
/// changed. A draw only reads, so the poll runs this. A review left as it
/// was is not written again. Returns whether any review changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        let stale: Vec<Option<usize>> = state
            .dialog
            .iter()
            .map(|dialog| (None, dialog))
            .chain(
                state
                    .covered_dialogs
                    .iter()
                    .enumerate()
                    .map(|(at, (dialog, _))| (Some(at), dialog)),
            )
            .filter_map(|(at, dialog)| match dialog {
                Dialog::PermissionReview(opened)
                    if !opened.invalidated && !holds(s, window, opened) =>
                {
                    Some(at)
                }
                Dialog::PermissionNote(opened) if opened.stale(s, window) => Some(at),
                Dialog::Details(opened)
                    if details::permission_review(opened)
                        .is_some_and(|review| review.stale(s, window)) =>
                {
                    Some(at)
                }
                _ => None,
            })
            .collect();
        for at in stale {
            let state = s.windows.get_mut(window);
            let dialog = match at {
                None => state.dialog.as_mut(),
                Some(at) => state.covered_dialogs.get_mut(at).map(|(dialog, _)| dialog),
            };
            match dialog {
                Some(Dialog::PermissionReview(opened)) => {
                    opened.invalidated = true;
                    changed = true;
                }
                Some(Dialog::PermissionNote(opened)) => {
                    opened.invalidate();
                    changed = true;
                }
                Some(Dialog::Details(opened)) => {
                    if let Some(review) = details::permission_review_mut(opened) {
                        review.invalidate();
                        changed = true;
                    }
                }
                _ => {}
            }
        }
    }
    changed
}

/// The local removal scene has no focused radio button. Use the same
/// choice as a press, without giving the scene access to the review id.
pub(crate) fn scene_choose_here(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(serial) = top(s, window).map(|opened| opened.serial) {
        choose(s, serial, RemovalScope::ThisComputer, tx);
    }
}

/// Chooses `scope` in the review numbered `serial` in the window `tx` runs
/// in. It sends nothing; a press drawn before the change acts no more.
fn choose(s: &mut App, serial: u64, scope: RemovalScope, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let offered = top(s, window).is_some_and(|opened| {
        opened.serial == serial
            && !opened.invalidated
            && opened.scope != scope
            && (scope == opened.initial.scope
                || opened
                    .local
                    .as_ref()
                    .is_some_and(|local| local.scope == scope))
    });
    if !offered {
        return;
    }
    if let Some(opened) = top_mut(s, window) {
        opened.scope = scope;
        opened.page += 1;
        tx.instant();
    }
}

/// The red button's press, drawn for the review numbered `serial` at its
/// scope change numbered `page`. It goes on only when it is this review's
/// own button in the window that holds it, no repeat of a key, nothing
/// covers the review, and everything the review showed still holds; a
/// press that finds anything changed sends nothing and leaves the review
/// saying so. With no connection nothing is sent and the gate is not
/// asked. The person's own pointer or keyboard sends the removal at once;
/// any other press first asks the computer check, and the removal goes only
/// once it is confirmed and the same review, at the same scope, still holds
/// on top of that window. The review closes once the removal is sent.
fn press(s: &mut App, serial: u64, page: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).menu.is_some() {
        return;
    }
    let Some(opened) = top(s, window).filter(|opened| opened.serial == serial) else {
        return;
    };
    if opened.invalidated {
        return;
    }
    if opened.page != page || !holds(s, window, opened) {
        if let Some(opened) = top_mut(s, window) {
            opened.invalidated = true;
        }
        tx.instant();
        return;
    }
    let review = opened.review().clone();
    let machine = opened.machine.as_deref();
    let in_details = opened.details.is_some();
    if reviews_now(s, machine, &opened.identity, in_details).is_none()
        || (machine.is_none() && !s.permissions_link())
        || review.operation().is_none()
    {
        return;
    }
    let reviewed = Reviewed {
        serial,
        page,
        machine: opened.machine.clone(),
        identity: opened.identity.clone(),
        initial: opened.initial.clone(),
        local: opened.local.clone(),
        link: opened.link.clone(),
        through: opened.through.clone(),
        review,
    };
    let summary = match (reviewed.review.scope, machine) {
        (RemovalScope::ThisComputer, None) => {
            "Revoke the selected permission on this computer".to_owned()
        }
        (RemovalScope::ThisComputer, Some(_)) => {
            reviewed.review.title.trim_end_matches('?').to_owned()
        }
        (RemovalScope::AllComputers, _) => {
            "Revoke the selected permission on all computers".to_owned()
        }
    };
    // The run of clicks is counted for this review's button at this scope
    // alone.
    let press = s.press_kind(&revoke_key(serial, page), tx);
    let arrival = reviewed.arrival(s);
    let current = {
        let reviewed = reviewed.clone();
        move |s: &App, owner: WindowId| reviewed.current(s, owner)
    };
    let Reviewed {
        machine,
        identity,
        through,
        review,
        ..
    } = reviewed;
    screen_reader::perform(
        s,
        tx,
        "permission-shared-revoke",
        summary,
        press,
        Target::new(current, arrival),
        move |s, tx| {
            let Some((grant, _, _)) = reviews_now(s, machine.as_deref(), &identity, in_details)
            else {
                return;
            };
            tx.instant();
            let grant = match &through {
                Some(through) if review.scope == RemovalScope::AllComputers => through.row.clone(),
                _ => grant,
            };
            let sent = match sent_to(review.scope, machine.as_deref(), through.as_ref()) {
                Some(machine) => {
                    s.revoke_paired_shared(machine, &grant, review.scope, review.frozen)
                }
                None => s.revoke_shared_permission(&grant, review.scope, review.frozen),
            };
            if sent {
                close_sent(s, tx);
            }
        },
    );
}

/// What the red button's press acted on: the review numbered `serial` at
/// its scope change numbered `page`, the two reviews it read when it
/// opened, the connection it was opened on, and the review of the scope
/// chosen.
#[derive(Clone)]
struct Reviewed {
    serial: u64,
    page: u64,
    machine: Option<String>,
    identity: Identity,
    initial: Review,
    local: Option<Review>,
    link: OverLink,
    through: Option<Through>,
    review: Review,
}

impl Reviewed {
    /// The removal the press names to the gate, while the same review, at
    /// the same scope change and not marked changed, is on top of the
    /// window `owner` with no menu over it, everything it showed still
    /// holds, and a removal can go out. None once any of that changed.
    fn current(&self, s: &App, owner: WindowId) -> Option<alfonso_core::gate::Operation> {
        if s.windows.get(owner).menu.is_some() || (self.machine.is_none() && !s.permissions_link())
        {
            return None;
        }
        let opened = top(s, owner)?;
        (opened.serial == self.serial
            && opened.page == self.page
            && !opened.invalidated
            && opened.initial == self.initial
            && opened.local == self.local
            && *opened.review() == self.review
            && holds(s, owner, opened))
        .then(|| {
            let to = sent_to(
                self.review.scope,
                self.machine.as_deref(),
                self.through.as_ref(),
            );
            operation(&self.review, to)
        })
        .flatten()
    }

    /// Whether what the review showed still reads the same just after one
    /// change from the connection: the same connection, the row reading
    /// the same for each scope, with the names of its computers as the
    /// list gives them and its holder's name as the fleet's own list gives
    /// it, which can change before the model is built again. A change to
    /// none of those costs a comparison of version numbers.
    fn arrival(&self, s: &App) -> impl FnMut(&Data, &Model) -> bool + 'static {
        let versions = |data: &Data| {
            (
                Shown::version(&data.permissions),
                Shown::version(&data.permission_removals),
                Shown::version(&data.fleet),
                Shown::version(&data.module_names),
                data.permission_reads.link(),
            )
        };
        let mut seen = versions(&s.data);
        let holder = listed(&s.data.permissions, &self.identity)
            .and_then(named_agent)
            .map(|agent| {
                (
                    agent.to_owned(),
                    s.data.fleet.name(agent).map(str::to_owned),
                )
            });
        let reviewed = self.clone();
        move |data: &Data, model: &Model| {
            if let Some(machine) = &reviewed.machine {
                return OverLink::now(data, Some(machine)).as_ref() == Some(&reviewed.link)
                    && still_listed(data, machine, &reviewed.identity);
            }
            if let Some(through) = &reviewed.through
                && (removal_link(data, &through.machine).as_ref() != Some(&through.link)
                    || !through
                        .row
                        .identity()
                        .is_some_and(|theirs| still_listed(data, &through.machine, &theirs)))
            {
                return false;
            }
            let now = versions(data);
            if now == seen {
                return true;
            }
            seen = now;
            let (held, removals) = (&data.permissions, &data.permission_removals);
            OverLink::now(data, None).as_ref() == Some(&reviewed.link)
                && reviews_in(
                    held,
                    removals,
                    model,
                    &data.machines(),
                    model.now,
                    &reviewed.identity,
                    (
                        data.module_names.permissions_revoke_all(),
                        reviewed.through.is_some(),
                    ),
                )
                .is_some_and(|(grant, initial, local)| {
                    let named = named_agent(grant).map(|agent| (agent, data.fleet.name(agent)));
                    initial == reviewed.initial
                        && local == reviewed.local
                        && named
                            == holder
                                .as_ref()
                                .map(|(agent, name)| (agent.as_str(), name.as_deref()))
                })
        }
    }
}

/// The arrows choose the other scope and take the keyboard with them, and
/// Space chooses the focused one. Return doesn't: a person who presses it on a
/// scope means the red button, and would then remove the permission from
/// fewer computers than they saw. Escape is left to the modal, which closes
/// the review and sends nothing.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let space = ev.key == Key::Text(" ".into());
    let arrow = matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right);
    if ev.mods != Mods::default() || !(space || arrow) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(serial) = top(s, window).map(|opened| opened.serial) else {
        return false;
    };
    let focused = tx.focused().map(str::to_owned);
    for scope in [RemovalScope::ThisComputer, RemovalScope::AllComputers] {
        if focused.as_deref() == Some(choice_key(scope).as_str()) {
            if !tx.key_repeat() {
                let scope = match scope {
                    RemovalScope::ThisComputer if arrow => RemovalScope::AllComputers,
                    RemovalScope::AllComputers if arrow => RemovalScope::ThisComputer,
                    focused => focused,
                };
                choose(s, serial, scope, tx);
                if arrow && top(s, window).is_some_and(|opened| opened.scope == scope) {
                    crate::ui::focus(tx, choice_key(scope));
                }
            }
            return true;
        }
    }
    false
}

/// Draws the review in the existing dialog frame: the header with Close,
/// the title, who holds the permission and what it covers, the scopes, the
/// warning while every computer is chosen, and the foot with Cancel, the
/// note where the person is asked, and the red button. A review whose
/// permission changed says only that, with Close.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let (title, invalidated, footer, confirm) = shared_words(s, opened);
    draw_frame(s, title, invalidated, footer, confirm, |body| {
        body.child(shared_body(s, opened))
    })
}

fn shared_words<'a>(
    s: &InWindow,
    opened: &'a Opened,
) -> (&'a str, bool, Option<&'static str>, Option<FootAction>) {
    let review = opened.review();
    let (serial, page) = (opened.serial, opened.page);
    (
        &review.title,
        opened.invalidated,
        review.footer,
        review.confirm.as_ref().map(|words| {
            confirm_button(s, words, serial, page, move |s, tx| {
                press(s, serial, page, tx)
            })
        }),
    )
}

fn shared_body(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let review = opened.review();
    // The warning keeps its room while this computer alone is chosen, so that
    // the red button doesn't move away under the pointer.
    let room = (!review.choices.is_empty()).then_some(rules::WARNING);
    let warned = review.warning.or(room);
    let linked = review.linked.as_ref().map(|linked| {
        let holder = opened
            .details
            .is_none()
            .then_some((linked.holder.as_str(), linked.agent.as_deref()));
        let mark = crate::panes::permissions::mark_of(
            s,
            s.id(),
            linked.plugin.as_deref(),
            linked.service.as_deref(),
            &linked.about,
            S16,
        );
        linked_body(
            s,
            col().w_full().min_w(0.).gap(S12),
            &linked.rows,
            holder,
            mark,
        )
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .children(linked)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .children(review.body.iter().map(|line| plain(line, p.ink_2))),
        )
        .children(
            review
                .removal_note
                .as_deref()
                .map(|note| plain(note, p.ink_2)),
        )
        .children((!review.choices.is_empty()).then(|| choices(s, opened, review)))
        .children(warned.map(|warning| {
            let line = match review.warning {
                Some(_) => row(),
                None => row().opacity(0.).a11y_hidden(),
            };
            line.w_full()
                .min_w(0.)
                .items_start()
                .gap(S6)
                .child(
                    el().pt(S2)
                        .child(icon(&icons::CLOCK, MARK, p.warn))
                        .a11y_hidden(),
                )
                .child(plain(warning, p.ink_2).grow(1.))
        }))
}

/// A removal on only the computer that served an ordinary row has no scope picker.
pub(crate) fn draw_note(
    s: &InWindow,
    opened: &crate::panes::permissions::removal_note::Opened,
) -> Frame {
    let confirm = note_button(s, opened);
    draw_frame(
        s,
        opened.title(),
        opened.invalidated(),
        None,
        Some(confirm),
        |body| note_body(s, opened, body),
    )
}

fn note_body(
    s: &InWindow,
    opened: &crate::panes::permissions::removal_note::Opened,
    body: El,
) -> El {
    let Some((question, holder, grant)) = opened.linked() else {
        return body.children(
            opened
                .paragraphs()
                .iter()
                .map(|line| plain(line, s.palette.ink_2)),
        );
    };
    let mark = crate::panes::permissions::mark_of(
        s,
        s.id(),
        grant.plugin.as_deref(),
        grant.service.as_deref(),
        &rules::About::of(grant),
        S16,
    );
    linked_body(
        s,
        body,
        question,
        holder.map(|holder| (holder, named_agent(grant))),
        mark,
    )
    .children(
        grant
            .removal_note
            .as_deref()
            .map(|note| plain(note, s.palette.ink_2)),
    )
}

fn linked_body(
    s: &InWindow,
    body: El,
    question: &rules::LinkedRows,
    holder: Option<(&str, Option<&str>)>,
    mark: El,
) -> El {
    use super::details::window::cards;
    use crate::ui::scale::{DETAILS_ROW, DETAILS_ROW_GAP};
    let words = |name: &str, scope: Option<&str>| {
        col()
            .min_w(0.)
            .shrink()
            .gap(S2)
            .child(
                text(name.to_owned())
                    .font(DETAILS_ROW)
                    .color(s.palette.ink)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .children(
                scope
                    .filter(|scope| !scope.is_empty() && *scope != name)
                    .map(|scope| cards::under(s, scope)),
            )
    };
    let first = row()
        .w_full()
        .min_w(0.)
        .gap(DETAILS_ROW_GAP)
        .center_y()
        .child(cards::picture(s, mark))
        .child(words(&question.subject, Some(&question.scope)).grow(1.))
        .children(holder.map(|(holder, agent)| {
            let agent = agent.and_then(|id| s.agent(id));
            row()
                .min_w(0.)
                .shrink()
                .gap(S6)
                .center_y()
                .children(agent.map(|agent| crate::ui::avatar(s, agent, S24).a11y_hidden()))
                .child(cards::title(s, holder).help(holder))
        }));
    body.child(first)
        .children((!question.also_ends.is_empty()).then(|| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .child(cards::line(s).mx(0.))
                .child(
                    text("This also ends:")
                        .font(TITLE)
                        .color(s.palette.ink)
                        .role("heading"),
                )
                .children(
                    question
                        .also_ends
                        .iter()
                        .map(|(name, scope)| words(name, scope.as_deref())),
                )
        }))
        .children(
            question
                .others_stay
                .then(|| plain("Other permissions stay in place.", s.palette.ink_2)),
        )
}

fn note_button(
    s: &InWindow,
    opened: &crate::panes::permissions::removal_note::Opened,
) -> FootAction {
    let serial = opened.serial();
    confirm_button(s, opened.confirm(), serial, 0, move |s, tx| {
        crate::panes::permissions::removal_note::confirm(s, serial, tx);
    })
}

pub(super) fn inside(s: &InWindow, opened: &Inside) -> window::Content {
    let (title, invalidated, words, confirm) = match opened {
        Inside::Shared(opened) => shared_words(s, opened),
        Inside::Note(opened) => (
            opened.title(),
            opened.invalidated(),
            None,
            Some(note_button(s, opened)),
        ),
    };
    let mut foot = Foot::new([]);
    foot.escape_action(alfonso_core::panes::details_dialog::window::BACK);
    let body = col().w_full().min_w(0.).padding(S16).gap(S12);
    let body = if invalidated {
        body.child(plain(rules::INVALIDATED, s.palette.ink_2))
    } else {
        foot.actions.extend(words.map(|words| footer(s, words)));
        foot.actions.extend(confirm);
        match opened {
            Inside::Shared(opened) => body.child(shared_body(s, opened)),
            Inside::Note(opened) => note_body(s, opened, body),
        }
    };
    window::Content {
        title: title.to_owned(),
        subtitle: None,
        body,
        foot,
    }
}

pub(crate) fn draw_frame(
    s: &InWindow,
    title: &str,
    invalidated: bool,
    footer_words: Option<&'static str>,
    confirm: Option<FootAction>,
    content: impl FnOnce(El) -> El,
) -> Frame {
    let p = &s.palette;
    let head = Head::new(s, rules::HEADER).title_content(
        row()
            .min_w(0.)
            .shrink()
            .gap(S8)
            .center_y()
            .child(icon(&icons::SHIELD, MARK, p.ink_2).a11y_hidden())
            .child(
                text(rules::HEADER)
                    .font(TITLE)
                    .color(p.ink)
                    .role("heading")
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
    );
    let heading = text(title.to_owned())
        .font(PAGE)
        .color(p.ink)
        .role("heading")
        .min_w(0.)
        .wrap();
    let mut body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .child(heading);
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    if invalidated {
        body = body.child(plain(rules::INVALIDATED, p.ink_2));
        foot.actions.push(button(s, CLOSE, rules::CLOSE, |s, tx| {
            super::close(s, tx);
        }));
    } else {
        body = content(body);
        foot.leading = Some(button(s, CANCEL, rules::CANCEL, |s, tx| {
            super::close(s, tx);
        }));
        foot.actions
            .extend(footer_words.map(|words| footer(s, words)));
        foot.actions.extend(confirm);
    }
    Frame {
        width: WIDTH,
        label: title.to_owned(),
        ground: Ground::Flat(p.sheet_2),
        // The keyboard starts on the review itself, never on the red
        // button, so a Return meant for something else sends nothing.
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

fn confirm_button(
    s: &InWindow,
    words: &str,
    serial: u64,
    page: u64,
    act: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(s, "permission-review-revoke", words, Weight::Danger).bind(|button| {
        button
            .key(revoke_key(serial, page))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(act)
    })
}

/// Words that wrap anywhere, so a long name or address never runs out of
/// the review.
pub(super) fn plain(words: &str, ink: rune::Color) -> El {
    text(words.to_owned())
        .font(TEXT)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// A foot button that takes an ordinary press.
pub(super) fn button(
    s: &App,
    key: &'static str,
    words: &str,
    act: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(s, key, words, Weight::Plain).bind(|button| {
        button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(act)
    })
}

/// The note beside a button whose press asks the person to verify first. Where a
/// long computer name widens the red button, the note's words give way.
pub(crate) fn footer(s: &App, words: &'static str) -> FootAction {
    let p = &s.palette;
    let width = super::line_width(words, TEXT.size, TEXT.line_height, TEXT.weight) + MARK + S4;
    FootAction::fixed(
        row()
            .min_w(0.)
            .shrink()
            .gap(S4)
            .center_y()
            .child(icon(super::presence::fingerprint(), MARK, p.ink_3).a11y_hidden())
            .child(
                text(words)
                    .font(TEXT)
                    .color(p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            ),
        width,
    )
}

/// Keep the same footer width when a service says it won't ask.
pub(crate) fn footer_slot(s: &App, words: &'static str, show: bool) -> FootAction {
    let width = super::line_width(words, TEXT.size, TEXT.line_height, TEXT.weight) + MARK + S4;
    if show {
        footer(s, words).bind(|el| el.w(width))
    } else {
        FootAction::fixed(row().w(width).min_w(0.).shrink().a11y_hidden(), width)
    }
}

/// The scopes the review offers, this computer first, each a radio
/// button with the computers it names under its title.
fn choices(s: &InWindow, opened: &Opened, review: &Review) -> El {
    let p = &s.palette;
    let count = review.choices.len();
    col()
        .key("permission-review-choices")
        .role("radiogroup")
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .children(review.choices.iter().enumerate().map(|(at, choice)| {
            let scope = choice.scope;
            let serial = opened.serial;
            let spoken = if choice.description.is_empty() {
                choice.title.clone()
            } else {
                format!("{}. {}", choice.title, choice.description)
            };
            row()
                .key(choice_key(scope))
                .role("radio")
                .label(spoken)
                .checked(choice.selected)
                .focusable(true)
                // One stop for the group, on what is chosen now.
                .tab_index(if choice.selected { BODY_TAB } else { -1 })
                .cursor(Cursor::Pointer)
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .px(S12)
                .py(S8)
                .border_sides([0., 0., if at + 1 < count { 1. } else { 0. }, 0.], p.rule)
                .border_layout()
                .child(level_with(
                    round_mark(p, choice.selected, true),
                    TITLE.line_height,
                ))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .gap(S2)
                        .a11y_hidden()
                        .child(
                            text(choice.title.clone())
                                .font(TITLE)
                                .color(p.ink)
                                .min_w(0.)
                                .wrap_anywhere(),
                        )
                        .children((!choice.description.is_empty()).then(|| {
                            text(choice.description.clone())
                                .font(META)
                                .color(p.ink_3)
                                .min_w(0.)
                                .wrap_anywhere()
                        })),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| choose(s, serial, scope, tx))
        }))
}

#[cfg(test)]
mod tests;
