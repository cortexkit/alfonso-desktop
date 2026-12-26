//! The permissions that count on the person's other computers, in the list
//! of the Permissions page.
//!
//! Every computer keeps its own permissions, and this app reads each paired
//! computer's list over that computer's own link. The page stays one list:
//! another computer's rows stand with the same holder's, after this
//! computer's, and say where they count. One permission that counts on
//! several computers comes from each of them and stands once, by the record
//! the person signed for it. A row's id names it only within the computer and
//! the module that gave it, so a row of another computer always comes with
//! that computer.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use super::everywhere::{Everywhere, Standing};
use super::{
    Card, Grant, Holder, HolderGroup, Inventory, List, Machines, Model, Notice, Operation,
    Permissions, RemovalScope, Removals, Review, Row, SharedRow, Shown, THIS_COMPUTER, View,
    Workers, card, holder_agent, holder_name, installed_module_denial, last_read, newest_named,
    no_permissions, paired, scope_words, sections, subject_text, view_of, workers_section,
};
use crate::computer_labels;
use crate::model::ago_phrase;

/// Whether the Permissions page lists what counts only on the person's other
/// computers. Read it only through [`offered`].
pub const OFFERED: bool = crate::permission_sign::OFFERED;

/// [`OFFERED`], or what a test or a picture set for its own thread.
pub fn offered() -> bool {
    SWITCHED.get().unwrap_or(OFFERED)
}

thread_local! {
    /// What a test or a picture set in place of [`OFFERED`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Has [`offered`] answer yes on this thread from now on, for a picture: it
/// is drawn by a program that ends with it.
pub fn offer_for_picture() {
    SWITCHED.set(Some(true));
}

/// Has [`offered`] answer `on` on this thread until the returned scope is
/// dropped, by the end of a test or by a panic unwinding through it.
#[cfg(any(test, feature = "test-support"))]
pub fn offer_for_tests(on: bool) -> Offered {
    Offered {
        before: SWITCHED.replace(Some(on)),
        _thread: std::marker::PhantomData,
    }
}

/// See [`offer_for_tests`]. It can't leave its thread, since what it sets is
/// that thread's alone.
#[cfg(any(test, feature = "test-support"))]
#[must_use = "the switch is set only while the scope is held"]
pub struct Offered {
    before: Option<bool>,
    _thread: std::marker::PhantomData<*const ()>,
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for Offered {
    fn drop(&mut self) {
        SWITCHED.set(self.before);
    }
}

/// How a paired computer's list can be read now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The rows held came over the link it has now, and may be revoked.
    Ready,
    /// It is connected and the first read over this link hasn't answered.
    /// Rows held meanwhile came over an earlier one.
    Reading,
    /// It isn't connected.
    Away,
    /// It is connected and the latest read failed.
    Failed,
    /// Its version doesn't share its list, or its removal, with a paired app.
    Older,
}

/// One paired computer, as the page needs it.
pub struct There<'a> {
    /// Names the computer in every key, press and answer: its machine id.
    pub machine: &'a str,
    /// What the page calls it.
    pub name: &'a str,
    pub reach: Reach,
    pub held: &'a Permissions,
    pub removals: &'a Removals,
    /// When its list last answered, in Unix milliseconds; none before it did.
    pub read_at: Option<i64>,
}

/// This computer, as the page needs it beside the others.
pub struct Here<'a> {
    pub held: &'a Permissions,
    pub removals: &'a Removals,
    /// Its machine id, by which another computer's list names it.
    pub machine: Option<&'a str>,
    /// How rows that wait for the person and lasting refusals are marked;
    /// none while they aren't.
    pub everywhere: Option<&'a Everywhere>,
}

/// Where a row of another computer counts, and what a press on it acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub machine: String,
    pub name: String,
    /// Why its buttons are off; none while they work.
    pub off: Option<String>,
    /// The exact row drawn.
    pub grant: Grant,
}

impl There<'_> {
    fn ready(&self) -> bool {
        self.reach == Reach::Ready
    }

    /// The line over the list for a computer whose rows may be out of date or
    /// missing; none for one that reads as it should.
    fn line(&self, now: i64) -> Option<String> {
        let name = self.name;
        let gone = match self.reach {
            Reach::Ready | Reach::Reading => return None,
            Reach::Older => {
                return Some(format!(
                    "{name} needs an update to show its permissions here."
                ));
            }
            Reach::Away => "isn\u{2019}t connected",
            Reach::Failed => "couldn\u{2019}t be read",
        };
        Some(match self.read_at {
            Some(at) => format!(
                "{name} {gone}. Its permissions are as of {}.",
                ago_phrase(now, at)
            ),
            None => format!("{name} {gone}, so its permissions aren\u{2019}t here."),
        })
    }

    /// Why nothing can be revoked on it now.
    pub fn off(&self) -> Option<String> {
        let name = self.name;
        Some(match self.reach {
            Reach::Ready => return None,
            Reach::Reading => format!("Reading {name}\u{2019}s permissions\u{2026}"),
            Reach::Away => format!("{name} isn\u{2019}t connected."),
            Reach::Failed => format!("{name} couldn\u{2019}t be read."),
            Reach::Older => format!("{name} needs an update."),
        })
    }
}

/// One permission in the order the page lists them: which computer's list
/// it comes from and its place among those that list shows.
pub struct Listed<'a> {
    /// 0 for this computer, then the others in the order given.
    pub source: usize,
    pub index: usize,
    pub grant: &'a Grant,
    /// The other computers whose lists hold the same record.
    also: Vec<usize>,
}

/// The record a row belongs to and its place in it, which name the same
/// permission on every computer. None for a permission of one computer, and
/// for a row that couldn't be read completely: nothing says that two such
/// rows are the same, however alike they read.
fn record(grant: &Grant) -> Option<(&str, &str)> {
    let shared = grant.shared.as_ref().filter(|_| !grant.flagged())?;
    Some((&shared.record_digest, &shared.row_key))
}

type Merged<'a> = Vec<(Holder, Vec<Listed<'a>>)>;

/// The groups of every list, those not held by workers and then those that
/// are. The first list is this computer's, whose groups and rows keep their
/// order and come first; `ready` says of the others whether they can be
/// revoked from, which decides whose row stands for a record that this
/// computer doesn't list.
fn merged<'a>(
    lists: &[(Option<&'a Inventory>, bool)],
    alfonso: Option<&str>,
) -> (Merged<'a>, Merged<'a>) {
    let mut preferred: Vec<usize> = (0..lists.len()).collect();
    preferred.sort_by_key(|at| (*at != 0, Reverse(lists[*at].1)));
    let mut stands: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for source in preferred {
        for grant in lists[source].0.into_iter().flat_map(Inventory::shown) {
            if let Some(record) = record(grant) {
                let on = stands.entry(record).or_default();
                if !on.contains(&source) {
                    on.push(source);
                }
            }
        }
    }
    let mut given: Merged<'a> = Vec::new();
    let mut workers: Merged<'a> = Vec::new();
    for (source, (inventory, _)) in lists.iter().enumerate() {
        let Some(inventory) = inventory else { continue };
        let (own, own_workers) = sections(inventory, alfonso);
        let mut index = 0;
        for (into, groups) in [(&mut given, own), (&mut workers, own_workers)] {
            for (holder, grants) in groups {
                let rows: Vec<Listed<'a>> = grants
                    .into_iter()
                    .filter_map(|grant| {
                        let at = index;
                        index += 1;
                        let on = record(grant).map(|record| &stands[&record]);
                        if on.is_some_and(|on| on[0] != source) {
                            return None;
                        }
                        Some(Listed {
                            source,
                            index: at,
                            grant,
                            also: on.map(|on| on[1..].to_vec()).unwrap_or_default(),
                        })
                    })
                    .collect();
                match into.iter_mut().find(|(held, _)| held.is(&holder)) {
                    Some((_, held)) => held.extend(rows),
                    None if rows.is_empty() => {}
                    None => into.push((holder, rows)),
                }
            }
        }
    }
    (ordered(given), ordered(workers))
}

/// Each group's dangerous rows first and its heading as its newest named row
/// gives it, as in the list of one computer.
fn ordered(mut groups: Merged<'_>) -> Merged<'_> {
    for (holder, rows) in &mut groups {
        if let Some(named) = newest_named(rows.iter().map(|row| row.grant)) {
            holder.clone_from(named);
        }
        rows.sort_by_key(|row| !row.grant.danger);
    }
    paired(groups)
}

fn lists<'a>(here: &'a Permissions, there: &[There<'a>]) -> Vec<(Option<&'a Inventory>, bool)> {
    std::iter::once((here.inventory.as_ref(), true))
        .chain(
            there
                .iter()
                .map(|one| (one.held.inventory.as_ref(), one.ready())),
        )
        .collect()
}

/// Every permission the page lists, in its order, which the arrow keys move
/// through: the workers' only while their section is open.
pub fn listed<'a>(
    here: &'a Permissions,
    there: &[There<'a>],
    alfonso: Option<&str>,
    workers: Workers,
) -> Vec<Listed<'a>> {
    let (given, held_by_workers) = merged(&lists(here, there), alfonso);
    let held_by_workers = if workers.open {
        held_by_workers
    } else {
        Vec::new()
    };
    given
        .into_iter()
        .chain(held_by_workers)
        .flat_map(|(_, rows)| rows)
        .collect()
}

/// The place in `listed` of the row that stands for `grant` of the list
/// `source`: itself, or the same record as another computer lists it.
pub fn place_of(listed: &[Listed<'_>], source: usize, grant: &Grant) -> Option<usize> {
    listed
        .iter()
        .position(|row| row.source == source && row.grant == grant)
        .or_else(|| {
            let of = record(grant)?;
            listed.iter().position(|row| record(row.grant) == Some(of))
        })
}

/// What one computer's own list drew, taken apart for the page's one list.
#[derive(Default)]
struct Parts {
    rows: HashMap<usize, Row>,
    /// The holders whose heading stands for every Fonso.
    everyone: Vec<Holder>,
    notices: Vec<(Holder, Notice)>,
}

impl Parts {
    fn of(list: &mut List) -> Self {
        let mut parts = Self::default();
        let workers = list.workers.iter_mut().flat_map(|w| w.groups.drain(..));
        for group in list.given.drain(..).chain(workers) {
            if group.everyone {
                parts.everyone.push(group.holder.clone());
            }
            parts
                .rows
                .extend(group.rows.into_iter().map(|row| (row.index, row)));
            let notices = group.notices.into_iter();
            parts
                .notices
                .extend(notices.map(|notice| (group.holder.clone(), notice)));
        }
        parts
    }
}

/// [`view_of`] for this computer's list and those of `there`. `reached` is
/// the row the keyboard is on: its list, as [`Listed::source`] counts them,
/// and its place there. With no other computer the page reads as
/// [`view_of`]'s, to the letter.
pub fn view(
    here: &Here<'_>,
    there: &[There<'_>],
    model: &Model,
    shown: Shown<'_>,
    workers: Workers,
    reached: Option<(usize, usize)>,
    now: i64,
) -> View {
    let cursor = |source: usize| {
        reached
            .filter(|(at, _)| *at == source)
            .map(|(_, index)| index)
    };
    let (alfonso, names, computers, called, zone) = (
        shown.alfonso,
        shown.names,
        shown.computers,
        shown.called,
        shown.zone,
    );
    let own = view_of(
        here.held,
        here.removals,
        model,
        shown,
        workers,
        cursor(0),
        now,
    );
    let mark = |list: &mut List, held: &Permissions, on: Option<&str>| {
        if let (Some(everywhere), Some(inventory)) = (here.everywhere, &held.inventory) {
            match on {
                None => everywhere.mark(list, inventory),
                Some(name) => Everywhere {
                    computer: Some(name.to_owned()),
                    services: everywhere.services.clone(),
                }
                .mark(list, inventory),
            }
        }
    };
    let answered = there.iter().any(|one| one.held.inventory.is_some());
    let (mut list, unread) = match own {
        View::List(mut list) => {
            mark(&mut list, here.held, None);
            if there.is_empty() {
                return View::List(list);
            }
            (*list, None)
        }
        other if !answered => return other,
        // The others' rows don't wait for this computer's.
        View::Reading => (List::empty(), Some(None)),
        View::Failed(reason) => (List::empty(), Some(Some(reason))),
    };
    list.missing
        .extend(unread.as_ref().and_then(|reason| reason.clone()));

    let mut parts = vec![Parts::of(&mut list)];
    for (at, one) in there.iter().enumerate() {
        list.missing.extend(one.line(now));
        let there_shown = Shown {
            alfonso,
            names,
            computers,
            called,
            connections: super::Connections::unsaid(),
            computer: Some(one.name),
            zone,
        };
        let Some(inventory) = &one.held.inventory else {
            parts.push(Parts::default());
            continue;
        };
        if one.ready() {
            if inventory.incomplete {
                list.missing.push(format!(
                    "Some permissions on {} couldn\u{2019}t be read. They don\u{2019}t count \
                     until they can.",
                    one.name
                ));
            }
            list.missing
                .extend(inventory.missing.iter().filter_map(|missing| {
                    last_read::missing_there(missing, inventory, now, &there_shown, one.name)
                }));
        }
        let View::List(mut its) = view_of(
            one.held,
            one.removals,
            model,
            there_shown,
            workers,
            cursor(at + 1),
            now,
        ) else {
            parts.push(Parts::default());
            continue;
        };
        mark(&mut its, one.held, Some(one.name));
        for line in std::mem::take(&mut its.saved) {
            if !list.saved.contains(&line) {
                list.saved.push(line);
            }
        }
        parts.push(Parts::of(&mut its));
    }

    let (given, held_by_workers) = merged(&lists(here.held, there), alfonso);
    let worker_count: usize = held_by_workers.iter().map(|(_, rows)| rows.len()).sum();
    let mut notices: Vec<(Holder, Notice)> = Vec::new();
    for part in &mut parts {
        for (holder, notice) in part.notices.drain(..) {
            // One removal can be missing from several computers' lists.
            let twice = notices.iter().any(|(_, held)| {
                held.identity.record_digest == notice.identity.record_digest
                    && held.identity.row_key == notice.identity.row_key
            });
            if !twice {
                notices.push((holder, notice));
            }
        }
    }
    let (worker_notices, given_notices): (Vec<_>, Vec<_>) = notices
        .into_iter()
        .partition(|(holder, _)| matches!(holder, Holder::Worker(_)));
    let noticed = !given_notices.is_empty() || !worker_notices.is_empty();
    let mut groups = |merged: Merged<'_>, notices: Vec<(Holder, Notice)>| {
        let mut built: Vec<HolderGroup> = merged
            .into_iter()
            .map(|(holder, listed)| group(here, there, model, &mut parts, holder, listed))
            .collect();
        for (holder, notice) in notices {
            match built.iter_mut().find(|group| group.holder.is(&holder)) {
                Some(group) => group.notices.push(notice),
                None => {
                    let mut group = heading(holder, model, false);
                    group.notices.push(notice);
                    built.push(group);
                }
            }
        }
        built
    };
    let given = groups(given, given_notices);
    let section = (worker_count > 0 || !worker_notices.is_empty()).then(|| {
        let open = if workers.open {
            groups(held_by_workers, worker_notices)
        } else {
            Vec::new()
        };
        workers_section(workers.open, worker_count, open)
    });
    let count = given.iter().map(|group| group.rows.len()).sum::<usize>() + worker_count;
    let bare = count == 0 && !noticed && list.missing.is_empty() && list.saved.is_empty();
    let waits = there
        .iter()
        .any(|one| one.reach == Reach::Reading && one.read_at.is_none());
    if bare && (waits || unread == Some(None)) {
        // Nothing is said to be empty before each computer that can answer
        // has.
        return View::Reading;
    }
    list.count = count.to_string();
    list.given = given;
    list.workers = section;
    list.empty = bare.then(no_permissions);
    View::List(Box::new(list))
}

/// A group with nothing under its heading yet.
fn heading(holder: Holder, model: &Model, everyone: bool) -> HolderGroup {
    HolderGroup {
        name: holder_name(&holder, model),
        agent: holder_agent(&holder).map(str::to_owned),
        installed_module: matches!(holder, Holder::InstalledModule { .. }),
        everyone,
        rows: Vec::new(),
        notices: Vec::new(),
        holder,
    }
}

fn group(
    here: &Here<'_>,
    there: &[There<'_>],
    model: &Model,
    parts: &mut [Parts],
    holder: Holder,
    listed: Vec<Listed<'_>>,
) -> HolderGroup {
    let everyone = parts
        .iter()
        .any(|part| part.everyone.iter().any(|held| held.is(&holder)));
    let mut group = heading(holder, model, everyone);
    let mixed = listed.iter().any(|row| row.source != 0);
    let subjects: Vec<String> = listed.iter().map(|row| subject_text(row.grant)).collect();
    for (row, subject) in listed.into_iter().zip(&subjects) {
        let Some(mut drawn) = parts[row.source].rows.remove(&row.index) else {
            continue;
        };
        drawn.alike = subjects.iter().filter(|other| *other == subject).count() > 1;
        if row.source == 0 {
            if mixed && alone(&row) {
                drawn.only = Some("only on this computer".into());
            }
            if let Some(SharedRow::Card(card)) = &mut drawn.shared {
                through_another(card, there, &row);
            }
        } else {
            of_another(&mut drawn, here, there, &row);
        }
        group.rows.push(drawn);
    }
    group
}

/// Completes the row of a permission that this computer and others list. If
/// this computer can't start its removal on all computers and another one
/// can, the row offers that removal. It also says how a removal that another
/// computer started is going.
fn through_another(card: &mut Card, there: &[There<'_>], row: &Listed<'_>) {
    if row.also.is_empty() {
        return;
    }
    if let Some(scopes) = &mut card.scopes
        && !scopes.all_computers
    {
        scopes.all_computers = through(there, row.grant).is_some();
    }
    let of = record(row.grant);
    card.message = card.message.or_else(|| {
        row.also.iter().find_map(|source| {
            let one = &there[source - 1];
            let mut its = one.held.inventory.as_ref()?.shown();
            let its = its.find(|grant| record(grant) == of)?;
            one.removals.message(&its.identity()?)
        })
    });
}

/// Whether the permission counts on one computer alone, as far as its row
/// says.
fn alone(row: &Listed<'_>) -> bool {
    row.also.is_empty()
        && row.grant.shared.as_ref().is_none_or(|shared| {
            !row.grant.flagged() && !shared.every_computer && shared.computers.len() == 1
        })
}

/// Makes `drawn`, a row as its own computer's list draws it, the page's: it
/// says where it counts, and offers what can be done from here.
fn of_another(drawn: &mut Row, here: &Here<'_>, there: &[There<'_>], row: &Listed<'_>) {
    let one = &there[row.source - 1];
    let off = one.off();
    if alone(row) {
        drawn.only = Some(format!("only on {}", one.name));
    } else if row.grant.flagged() {
        drawn.only = Some(format!("on {}", one.name));
    }
    if let Some(control) = &mut drawn.revoke {
        // Its press asks first, naming the computer.
        control.label = "Revoke\u{2026}";
    }
    if let Some(SharedRow::Card(card)) = &mut drawn.shared {
        let Card {
            computers, scopes, ..
        } = &mut **card;
        // Its own service marks the computer it runs on, which isn't the one
        // this app runs on.
        for computer in computers {
            computer.this_computer =
                (here.machine == Some(&*computer.machine_id)).then_some(THIS_COMPUTER);
        }
        *scopes = one
            .held
            .inventory
            .as_ref()
            .and_then(|inventory| card::scopes_in(inventory, one.removals, row.grant, true));
    }
    match &mut drawn.standing {
        // Both are signed on the computer that lists them.
        Some(Standing::Waiting { asks, .. }) => *asks = false,
        Some(no @ Standing::No) => {
            let more = match row.also.len() {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            *no = Standing::NoThere {
                line: format!("Not allowed on {}{more}. Change it there.", one.name),
            };
        }
        _ => {}
    }
    drawn.there = Some(Place {
        machine: one.machine.to_owned(),
        name: one.name.to_owned(),
        off,
        grant: row.grant.clone(),
    });
}

/// What is asked before a permission of one other computer is revoked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    /// Whose permission it is, for what, and what its module says will
    /// change.
    pub paragraphs: Vec<String>,
    pub confirm: &'static str,
}

/// The question for `grant`, a row of `one`'s list that counts there alone.
/// `shown` is what the page is drawn for, so the question says of the
/// permission what its row does.
pub fn question(one: &There<'_>, model: &Model, grant: &Grant, shown: &Shown<'_>) -> Question {
    let name = one.name;
    let mut paragraphs = vec![format!(
        "For: {}",
        super::group_name(one.held, model, grant)
    )];
    let subject = subject_text(grant);
    if !subject.trim().is_empty() {
        paragraphs.push(format!("Permission: {subject}"));
    }
    if let Some(inventory) = &one.held.inventory {
        let scope = scope_words(grant, &Machines::of(inventory, shown.called), shown);
        if !scope.trim().is_empty() {
            paragraphs.push(format!("Scope: {scope}"));
        }
    }
    paragraphs.extend(grant.removal_note.clone());
    let (title, confirm) = if installed_module_denial(grant) {
        (
            format!("Remove this \u{2018}Don\u{2019}t allow\u{2019} rule on {name}?"),
            "Remove rule",
        )
    } else {
        (format!("Revoke this on {name}?"), "Revoke")
    };
    Question {
        title,
        paragraphs,
        confirm,
    }
}

/// The review of `grant`, a permission of `one`'s list that counts on several
/// computers, for `scope`, where [`RemovalScope::ThisComputer`] is `one`.
pub fn review(
    one: &There<'_>,
    model: &Model,
    called: &computer_labels::Machines<'_>,
    grant: &Grant,
    scope: RemovalScope,
) -> Option<Review> {
    let mut review = super::review_of(one.held, one.removals, model, called, grant, scope, true)?;
    let name = one.name;
    for choice in &mut review.choices {
        if choice.scope == RemovalScope::ThisComputer {
            choice.title = format!("On {name}");
        }
    }
    if scope == RemovalScope::ThisComputer {
        review.title = format!("Revoke this on {name}?");
        if let Some(confirm) = &mut review.confirm {
            *confirm = format!("Revoke on {name}");
        }
    }
    Some(review)
}

/// The other computer through which `grant`, a permission this computer lists
/// too, can be removed on all computers, and its own row there: one that can
/// be revoked from and whose list says it takes that removal. None for a
/// permission of one computer.
pub fn through<'a, 'b>(
    there: &'a [There<'b>],
    grant: &Grant,
) -> Option<(&'a There<'b>, &'b Grant)> {
    let of = record(grant)?;
    there.iter().filter(|one| one.ready()).find_map(|one| {
        let inventory = one.held.inventory.as_ref()?;
        let its = inventory.shown().find(|row| record(row) == Some(of))?;
        card::scopes_in(inventory, one.removals, its, true)?
            .all_computers
            .then_some((one, its))
    })
}

/// The review of this computer's `grant` for `scope` while the removal on
/// all computers goes through another one ([`through`]).
pub fn review_through(
    held: &Permissions,
    removals: &Removals,
    model: &Model,
    called: &computer_labels::Machines<'_>,
    grant: &Grant,
    scope: RemovalScope,
) -> Option<Review> {
    let offered = card::scopes(held, removals, grant, false).map(|offered| card::Scopes {
        all_computers: true,
        ..offered
    });
    super::review::review_offering(
        removals,
        &Machines::of(held.inventory.as_ref()?, called),
        grant,
        &super::group_name(held, model, grant),
        scope,
        offered,
    )
}

/// `operation` as a press on another computer's row names it to the input
/// gate: with that computer, by its machine id, so a press for one computer
/// never counts for another. The target is a JSON array of a fixed word, the
/// machine id and the operation's own target, so no part can be read as
/// another.
pub fn operation_on(machine: &str, operation: Operation) -> Operation {
    Operation {
        target: serde_json::json!(["paired", machine, operation.target]).to_string(),
        ..operation
    }
}

#[cfg(test)]
mod tests;
