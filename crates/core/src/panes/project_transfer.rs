//! Bringing a project's backed-up files from its folder on one computer to
//! its folder on another: which folders may be chosen, what a review of one
//! choice may read and send, and what becomes of each of the two writes
//! (`backup.project_run` and `project_files.bring`) once it is pressed.
//! Nothing here reads or sends: the app feeds in what it observes and acts
//! on what these rules answer.
//!
//! A computer is named by the fleet's machine id, and a folder by that
//! computer's own path string, compared exactly: never by a shown name, a
//! rewritten separator or a guessed folder. A pairing is told apart from a
//! mere new connection by the pairing's id, which counts only when it was
//! read over the computer's latest link ([`Paired::pairing_id`]).
//!
//! Each write is held app-wide in [`Records`], one record per exclusion
//! target, from its press until a decoded answer settles it or it is
//! released. A write whose answer was lost keeps its request key, and only
//! Try again on that record sends to its target again. Withdrawals of a
//! paired computer's shared folders are kept in [`Marks`], so a withdrawn
//! path is never offered again until that computer lists it once more.

use std::collections::{BTreeMap, BTreeSet};

use subc_client_rs::CallError;

use crate::gate::Operation;
use crate::panes::details_dialog::remote_actions::Offer;
use crate::panes::projects::folders;
use crate::wire::Op;
use crate::wire::backup::{self, Failure, Refusal, Request, Roster};
use crate::wire::conn::DetailsUnavailable;
use crate::wire::outbox;
use crate::wire::project_files::{
    self, Changes, List, Names, PREVIEW_PAGE, Pair, PreviewPage, ProjectRun, Refused, SavedPair,
    Source,
};
use crate::wire::projects::Listing;

/// How a paired computer's catalog says its shared listing of projects
/// stands over the computer's current link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// The listing's offer stands.
    Stands,
    /// The computer withdrew the listing's offer, perhaps offering it again
    /// since.
    Withdrawn,
    /// The session the catalog came over is gone: the computer may only be
    /// reconnecting.
    Lapsed,
}

/// What a paired computer's catalog over its current link shares, for each
/// operation these rules use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offers {
    /// Its listing of projects and their folders.
    pub listing: Offer,
    /// `backup.computers`.
    pub roster: Offer,
    /// `project_files.sources`.
    pub sources: Offer,
    /// `project_files.preview`.
    pub preview: Offer,
    /// `backup.project_run`.
    pub run: Offer,
    /// `project_files.bring`.
    pub bring: Offer,
}

impl Offers {
    /// What the catalog says of `op`; unknown for an operation these rules
    /// don't send.
    pub fn of(&self, op: Op) -> Offer {
        match op {
            Op::BackupComputers => self.roster,
            Op::ProjectFilesSources => self.sources,
            Op::ProjectFilesPreview => self.preview,
            Op::BackupProjectRun => self.run,
            Op::ProjectFilesBring => self.bring,
            _ => Offer::Unknown,
        }
    }
}

/// The catalog a paired computer gave over its current link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub token: Token,
    pub offers: Offers,
    /// Numbers each catalog the app received, so that a press drawn over
    /// one catalog never acts over a later one.
    pub receipt: u64,
}

/// A paired computer's current link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// Its binding number: every new link gets a new, higher one.
    pub binding: u64,
    /// The catalog the computer gave over this link: `None` until it has
    /// said, and for one that came over an earlier link.
    pub catalog: Option<Catalog>,
}

/// A computer of the account's paired inventory, as the app observes it
/// now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    /// The pairing's fingerprint. Pairing again with the same key keeps it,
    /// so it alone doesn't tell one pairing from the next.
    pub fingerprint: String,
    /// `None` while the computer has no link.
    pub link: Option<Link>,
    /// The pairing's id as Connected Devices there last said it
    /// (`approval_keys.pairing_id`). Pairing again gives a new one. A plain
    /// reconnect keeps the one held, and so does a failed read, whichever
    /// link it came over.
    pub cached_pairing_id: Option<String>,
    /// The binding the read that gave `cached_pairing_id` went over.
    pub status_binding: Option<u64>,
    /// The newest binding the app observed for the computer, kept after its
    /// link drops.
    pub last_binding: Option<u64>,
}

impl Paired {
    /// The pairing's id, when it is known to be the current pairing's: read
    /// over the computer's latest binding, which is its current link's when
    /// it has one. An id read over an earlier link, while the read over the
    /// newest one is pending or failed, is unknown; so is an id of a
    /// computer without a link that has had a newer link since the read.
    pub fn pairing_id(&self) -> Option<&str> {
        let latest = self.link.map(|link| link.binding).or(self.last_binding)?;
        if self.status_binding == Some(latest) {
            self.cached_pairing_id.as_deref()
        } else {
            None
        }
    }

    /// Whether `op` can be sent to the computer now.
    fn reach(&self, op: Op) -> Reach {
        let Some(catalog) = self.link.and_then(|link| link.catalog) else {
            return Reach::Waiting;
        };
        match (catalog.token, catalog.offers.of(op)) {
            (Token::Lapsed, _) | (_, Offer::Unknown) => Reach::Waiting,
            (_, Offer::Absent) => Reach::Withdrawn,
            (Token::Stands, Offer::Shared) => Reach::Ready,
            // A session that stands while its listing's offer was withdrawn:
            // nothing is sent over it until the offer stands again.
            (Token::Withdrawn, Offer::Shared) => Reach::Waiting,
        }
    }
}

/// Whether an operation can be sent to a paired computer now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Ready,
    /// Not now: no link or catalog yet, a lapsed session, an offer the
    /// computer hasn't stated, or a withdrawn listing.
    Waiting,
    /// The computer withdrew the operation's offer.
    Withdrawn,
}

/// What a computer is to the app now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// The computer the app runs on.
    Here,
    Paired(Paired),
    /// The fleet names it, but the account's paired inventory no longer
    /// lists its pairing.
    Unpaired,
}

/// Where `project`'s folders are on the computer whose listing this is:
/// each path once, in the listing's order. A project is found by its id
/// alone, never by its name.
pub fn listed_paths(listing: &Listing, project: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for folder in listing.project(project).map(folders).unwrap_or_default() {
        if !paths.iter().any(|path| path == folder.path) {
            paths.push(folder.path.to_owned());
        }
    }
    paths
}

/// Whether `listing` names `path` as a folder of `project`.
fn lists(listing: &Listing, project: &str, path: &str) -> bool {
    listing
        .project(project)
        .is_some_and(|row| folders(row).iter().any(|folder| folder.path == path))
}

/// What a destination's `backup.computers` read says of a source. The
/// source and the destination are told apart only by the fleet's machine
/// id: a null, a missing row or two rows naming one machine never match.
/// The match holds both ways: each of the two computers' machines names
/// only its own row, and so does each one's backup id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RosterCheck {
    /// The source is the computer with backup id `source` in the
    /// destination's backup account.
    Matched { source: String },
    /// The read failed or was refused, its page names a further one,
    /// whatever rows it holds, or it is malformed: another row gives the
    /// source's or the destination's backup id, or the destination's
    /// machine. Only a retry of the read is offered.
    ReadFailed,
    /// The destination has no backup account, or the read's own row isn't
    /// the destination.
    NoAccount,
    /// The account names no single computer as the source: no row for its
    /// machine, only rows without a machine, or two rows. Only a retry of
    /// the read is offered.
    NotInAccount,
    /// The destination doesn't serve the read: its engram is older, or it
    /// has none.
    Unsupported,
}

impl RosterCheck {
    /// Whether the one action offered is to read the roster again.
    pub fn retry_read(&self) -> bool {
        matches!(self, Self::ReadFailed | Self::NotInAccount)
    }
}

/// Checks a `backup.computers` read sent to the computer `destination` for
/// the computer `source`, both by machine id. Incompleteness is decided
/// first, so a partial page is never judged by the rows it lacks. The
/// read's own row must be the destination, and exactly one other row the
/// source. No other row may give either one's backup id, since the id would
/// then name two computers, nor the destination's machine, since the
/// destination would then have two backup ids.
pub fn check_roster(
    read: &Result<Roster, Failure>,
    destination: &str,
    source: &str,
) -> RosterCheck {
    let rows = match read {
        Ok(Roster::Complete(rows)) => rows,
        Ok(Roster::Incomplete) => return RosterCheck::ReadFailed,
        Err(Failure::Refused(refusal)) => {
            return match Refused::of(refusal) {
                Refused::NotEnrolled => RosterCheck::NoAccount,
                Refused::Unsupported => RosterCheck::Unsupported,
                _ => RosterCheck::ReadFailed,
            };
        }
        Err(_) => return RosterCheck::ReadFailed,
    };
    let mut own = rows.iter().filter(|row| row.this_computer);
    let own = match (own.next(), own.next()) {
        (Some(row), None) if row.machine.as_deref() == Some(destination) => row,
        _ => return RosterCheck::NoAccount,
    };
    let mut named = rows
        .iter()
        .filter(|row| row.machine.as_deref() == Some(source));
    let named = match (named.next(), named.next()) {
        (Some(row), None) if !row.this_computer => row,
        _ => return RosterCheck::NotInAccount,
    };
    let shared = |id: &str| rows.iter().filter(|row| row.computer == id).count() > 1;
    let destination_twice = rows
        .iter()
        .filter(|row| row.machine.as_deref() == Some(destination))
        .count()
        > 1;
    if destination_twice || shared(&own.computer) || shared(&named.computer) {
        return RosterCheck::ReadFailed;
    }
    RosterCheck::Matched {
        source: named.computer.clone(),
    }
}

/// Withdrawals of paired computers' shared folders, as the app observed
/// them. They are kept in memory app-wide and never written to disk, and
/// they are not a record of where folders are: only of what must stay
/// hidden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// Withdrawn paths, as (machine, project, path).
    paths: BTreeSet<(String, String, String)>,
    /// Computers whose whole listing was withdrawn, by machine, each with
    /// the (project, path) pairs a current listing has contained since.
    listings: BTreeMap<String, BTreeSet<(String, String)>>,
}

impl Marks {
    /// The computer `machine` withdrew its listing: every path of it is
    /// blocked, those known now and those first learned later alike, until
    /// a current listing contains it. Returns whether the marks changed.
    pub fn listing_withdrawn(&mut self, machine: &str) -> bool {
        match self.listings.get_mut(machine) {
            Some(revalidated) => {
                let changed = !revalidated.is_empty();
                revalidated.clear();
                changed
            }
            None => {
                self.listings.insert(machine.to_owned(), BTreeSet::new());
                true
            }
        }
    }

    /// The computer `machine` no longer shares its folder `path` of
    /// `project`: it withdrew it, or a current listing of it lacks it.
    /// Returns whether the marks changed.
    pub fn path_withdrawn(&mut self, machine: &str, project: &str, path: &str) -> bool {
        self.paths
            .insert((machine.to_owned(), project.to_owned(), path.to_owned()))
    }

    /// A current listing of `machine`, read over an offer that stands. It
    /// clears the path marks of the paths it contains, and under a listing
    /// mark it revalidates exactly the paths it contains, so one revalidated
    /// before and lacking now is blocked again. Each of `known`, a project
    /// and path the app holds for `machine` (such as a saved pair's source),
    /// that it lacks is marked. Returns whether the marks changed.
    pub fn listed<'k>(
        &mut self,
        machine: &str,
        listing: &Listing,
        known: impl IntoIterator<Item = (&'k str, &'k str)>,
    ) -> bool {
        let before = self.paths.len();
        self.paths
            .retain(|(held, project, path)| held != machine || !lists(listing, project, path));
        let mut changed = self.paths.len() != before;
        if let Some(revalidated) = self.listings.get_mut(machine) {
            let contained = contents(listing);
            if *revalidated != contained {
                *revalidated = contained;
                changed = true;
            }
        }
        for (project, path) in known {
            if !lists(listing, project, path) {
                changed |= self.path_withdrawn(machine, project, path);
            }
        }
        changed
    }

    /// Whether a mark blocks `machine`'s folder `path` of `project`.
    pub fn covers(&self, machine: &str, project: &str, path: &str) -> bool {
        let path_mark = self
            .paths
            .iter()
            .any(|(held, of, at)| held == machine && of == project && at == path);
        let listing_mark = self.listings.get(machine).is_some_and(|revalidated| {
            !revalidated
                .iter()
                .any(|(of, at)| of == project && at == path)
        });
        path_mark || listing_mark
    }
}

/// Every (project, path) pair `listing` names.
fn contents(listing: &Listing) -> BTreeSet<(String, String)> {
    let mut contained = BTreeSet::new();
    for row in listing.projects.iter().flatten() {
        if let Some(id) = row.id() {
            for folder in folders(row) {
                contained.insert((id.to_owned(), folder.path.to_owned()));
            }
        }
    }
    contained
}

/// A folder: its computer by machine id, and the folder by that computer's
/// own path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub machine: String,
    pub path: String,
}

/// One computer as the picker and a review read it, for one project.
#[derive(Clone, Debug)]
pub struct Computer<'a> {
    pub machine: &'a str,
    pub seen: Seen,
    /// Its listing of projects while it is current: a paired computer's as
    /// read over the offer that stands now, this computer's its own. `None`
    /// while it isn't read, is out of date, or isn't offered.
    pub listing: Option<&'a Listing>,
    /// The pairs its latest `project_files.sources` read gave for the
    /// project; `None` until one answered.
    pub saved: Option<&'a [SavedPair]>,
}

/// Where a computer stands as the source of a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    /// It lists the folder now.
    Online,
    /// Linked, but its listing isn't current yet.
    Checking,
    /// No link, no catalog yet, or a lapsed session: it may be
    /// reconnecting. Only a pair the destination reports can be refreshed
    /// from it.
    Away,
    /// Unpaired, withdrawn, or no longer listing the folder: the path is
    /// hidden and nothing is sent for it.
    Blocked,
}

/// Whether a computer can receive a copy: read its roster and saved pairs,
/// preview and copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receiver {
    Ready,
    /// It hasn't said yet whether it shares all of them, or is
    /// reconnecting.
    Checking,
    /// It doesn't share one of them: its engram is older, or it has none.
    Unsupported,
}

/// What a receiver is asked, before and during a copy.
const RECEIVING: [Op; 4] = [
    Op::BackupComputers,
    Op::ProjectFilesSources,
    Op::ProjectFilesPreview,
    Op::ProjectFilesBring,
];

impl Computer<'_> {
    /// Where the computer stands as a source: of `project`'s folder `path`
    /// when one is given, otherwise as a computer. A withdrawal mark blocks
    /// a path even while its computer is only away.
    pub fn source_state(&self, project: &str, path: Option<&str>, marks: &Marks) -> SourceState {
        if path.is_some_and(|path| marks.covers(self.machine, project, path)) {
            return SourceState::Blocked;
        }
        match &self.seen {
            Seen::Unpaired => return SourceState::Blocked,
            Seen::Here => {}
            Seen::Paired(paired) => match paired.link.and_then(|link| link.catalog) {
                None => return SourceState::Away,
                Some(catalog) => match catalog.token {
                    Token::Lapsed => return SourceState::Away,
                    Token::Withdrawn => return SourceState::Blocked,
                    Token::Stands if catalog.offers.listing == Offer::Absent => {
                        return SourceState::Blocked;
                    }
                    Token::Stands => {}
                },
            },
        }
        match (self.listing, path) {
            (None, _) => SourceState::Checking,
            (Some(listing), Some(path)) if !lists(listing, project, path) => SourceState::Blocked,
            (Some(_), _) => SourceState::Online,
        }
    }

    fn receiver(&self) -> Receiver {
        match &self.seen {
            Seen::Here => Receiver::Ready,
            // Never a destination: the picker leaves an unpaired computer
            // out before asking.
            Seen::Unpaired => Receiver::Checking,
            Seen::Paired(paired) => {
                let reach = RECEIVING.map(|op| paired.reach(op));
                if reach.contains(&Reach::Withdrawn) {
                    Receiver::Unsupported
                } else if reach.iter().all(|reach| *reach == Reach::Ready) {
                    Receiver::Ready
                } else {
                    Receiver::Checking
                }
            }
        }
    }

    /// The folders of `project` its current listing names.
    fn holds(&self, project: &str) -> Vec<String> {
        self.listing
            .map(|listing| listed_paths(listing, project))
            .unwrap_or_default()
    }
}

/// The computers each named once in `computers`: one named twice can't be
/// told apart from the other, so neither is used.
fn named_once<'c, 'a>(computers: &'c [Computer<'a>]) -> Vec<&'c Computer<'a>> {
    computers
        .iter()
        .filter(|computer| find(computers, computer.machine).is_some())
        .collect()
}

/// The one computer named `machine`, when exactly one is.
fn find<'c, 'a>(computers: &'c [Computer<'a>], machine: &str) -> Option<&'c Computer<'a>> {
    let mut named = computers
        .iter()
        .filter(|computer| computer.machine == machine);
    match (named.next(), named.next()) {
        (Some(computer), None) => Some(computer),
        _ => None,
    }
}

/// What a copy through a choice is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The first copy through this pair: its source must list the folder
    /// now.
    First,
    /// A pair the destination has brought through before, exactly as its
    /// latest `sources` read reported it.
    Refresh(Box<SavedPair>),
}

/// A source folder and a destination folder of one project, on two
/// computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub project: String,
    pub source: Place,
    pub destination: Place,
    pub kind: Kind,
    /// Online for a first copy; for a saved pair, online, checking or away.
    pub source_state: SourceState,
    pub receiver: Receiver,
}

impl Choice {
    /// Whether a review of the choice can read the roster and preview now.
    pub fn ready(&self) -> bool {
        self.receiver == Receiver::Ready
            && match self.kind {
                Kind::First => self.source_state == SourceState::Online,
                Kind::Refresh(_) => self.source_state != SourceState::Blocked,
            }
    }
}

/// Every choice of a project's picker, and the computers holding the
/// project that can't be a source now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picker {
    pub choices: Vec<Choice>,
    /// By machine id: away with no saved pair to refresh, so the person is
    /// asked to connect it once, or blocked. A machine named twice is
    /// blocked, since it can't be told apart.
    pub unreached: Vec<(String, SourceState)>,
}

/// The picker of `project` over `computers`: each computer the app holds
/// for the project, this one included. Every computer that lists a folder
/// of the project now receives into that folder, from each folder of
/// every other computer: those its current listing names, or, from a source
/// that is away or still being checked, the pairs the destination reports.
/// A saved pair without a source machine, or a pair two differing rows
/// report, is never offered: nothing is guessed from names.
pub fn picker(project: &str, computers: &[Computer<'_>], marks: &Marks) -> Picker {
    let mut picker = Picker::default();
    let usable = named_once(computers);
    let twice: BTreeSet<&str> = computers
        .iter()
        .map(|computer| computer.machine)
        .filter(|machine| find(computers, machine).is_none())
        .collect();
    picker.unreached.extend(
        twice
            .into_iter()
            .map(|machine| (machine.to_owned(), SourceState::Blocked)),
    );
    // A destination must list its folder now, over an offer that stands.
    let receivers: Vec<(&Computer<'_>, Vec<String>)> = usable
        .iter()
        .filter(|computer| computer.source_state(project, None, marks) == SourceState::Online)
        .map(|computer| (*computer, computer.holds(project)))
        .filter(|(_, roots)| !roots.is_empty())
        .collect();
    for source in &usable {
        let state = source.source_state(project, None, marks);
        let paths = match state {
            SourceState::Online => source.holds(project),
            _ => Vec::new(),
        };
        let mut offered = false;
        for (destination, roots) in &receivers {
            if destination.machine == source.machine {
                continue;
            }
            let receiver = destination.receiver();
            for root in roots {
                let saved = saved_pairs(destination.saved, source.machine, root);
                let found: Vec<(String, Kind)> = match state {
                    SourceState::Online => paths
                        .iter()
                        .map(|path| {
                            let kind = saved.get(path.as_str()).map_or(Kind::First, |pair| {
                                Kind::Refresh(Box::new((*pair).clone()))
                            });
                            (path.clone(), kind)
                        })
                        .collect(),
                    SourceState::Away | SourceState::Checking => saved
                        .iter()
                        .map(|(path, pair)| {
                            ((*path).to_owned(), Kind::Refresh(Box::new((*pair).clone())))
                        })
                        .collect(),
                    SourceState::Blocked => Vec::new(),
                };
                for (path, kind) in found {
                    if marks.covers(source.machine, project, &path) {
                        continue;
                    }
                    offered = true;
                    picker.choices.push(Choice {
                        project: project.to_owned(),
                        source: Place {
                            machine: source.machine.to_owned(),
                            path,
                        },
                        destination: Place {
                            machine: destination.machine.to_owned(),
                            path: root.clone(),
                        },
                        kind,
                        source_state: state,
                        receiver,
                    });
                }
            }
        }
        if !offered && matches!(state, SourceState::Away | SourceState::Blocked) {
            picker.unreached.push((source.machine.to_owned(), state));
        }
    }
    picker
}

/// Whether `row` is a pair from the computer `machine` into `root`.
fn pair_into(row: &SavedPair, machine: &str, root: &str) -> bool {
    row.from.machine.as_deref() == Some(machine) && row.target_root == root
}

/// The one pair `rows` report: none when there is no row, or when two rows
/// differ. Copies of one row are one pair. The picker, a review refreshing
/// a pair and a Try again of a refresh whose answer was lost all decide a
/// pair this way.
fn one_pair<'a>(mut rows: impl Iterator<Item = &'a SavedPair>) -> Option<&'a SavedPair> {
    let first = rows.next()?;
    rows.all(|row| row == first).then_some(first)
}

/// The pairs `saved` reports from the computer `machine` into `root`, by
/// source path: only rows that name the machine, and only paths that no two
/// differing rows name.
fn saved_pairs<'a>(
    saved: Option<&'a [SavedPair]>,
    machine: &str,
    root: &str,
) -> BTreeMap<&'a str, &'a SavedPair> {
    // Group borrowed rows once, rather than rescanning the whole reply
    // for every path. The destination need not list copies together.
    let mut rows: Vec<_> = saved
        .unwrap_or_default()
        .iter()
        .filter(|row| pair_into(row, machine, root))
        .collect();
    rows.sort_unstable_by_key(|row| row.from.path.as_str());
    rows.chunk_by(|a, b| a.from.path == b.from.path)
        .filter_map(|group| one_pair(group.iter().copied()))
        .map(|pair| (pair.from.path.as_str(), pair))
        .collect()
}

/// The one pair `saved` reports from `machine`'s folder `path` into `root`:
/// none when no row names it, or when differing rows do. It scans the rows
/// in place, since an open review asks it on every poll of what the app
/// holds.
fn reported<'a>(
    saved: Option<&'a [SavedPair]>,
    machine: &str,
    path: &str,
    root: &str,
) -> Option<&'a SavedPair> {
    one_pair(
        saved
            .unwrap_or_default()
            .iter()
            .filter(|row| pair_into(row, machine, root) && row.from.path == path),
    )
}

/// The computers to read `project_files.sources` from for `project`: each
/// one, this computer included, that holds a current folder of the project
/// and can be asked now. A computer is read once however many folders it
/// holds, and one that holds none is never read.
pub fn receivers(project: &str, computers: &[Computer<'_>]) -> Vec<String> {
    named_once(computers)
        .into_iter()
        .filter(|computer| !computer.holds(project).is_empty())
        .filter(|computer| match &computer.seen {
            Seen::Here => true,
            Seen::Paired(paired) => paired.reach(Op::ProjectFilesSources) == Reach::Ready,
            Seen::Unpaired => false,
        })
        .map(|computer| computer.machine.to_owned())
        .collect()
}

/// The kind of an outcome, which the app words with its own plain words.
/// The kinds stay distinct, and engram's own sentence is never shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// The point is no longer kept (`generation_unavailable`): only a
    /// preview of the latest point goes on.
    Expired,
    /// Another engram run holds the one run slot: a new press, with a new
    /// key.
    Busy,
    /// The receiving computer has no approval key set up: setup is needed
    /// there, and a fresh preview after it.
    SetupNeeded,
    /// The receiving computer's confirmation was declined, or couldn't be
    /// asked for another reason: not run.
    NotRun,
    /// The source has no published backup of the project, or nothing of it
    /// to back up.
    NotBackedUp,
    /// The computer has no backup account.
    NoAccount,
    /// The destination folder isn't a bound folder of the project there.
    NoBoundDestination,
    /// The computer doesn't serve the operation: a missing module or an
    /// unknown method.
    Unsupported,
    /// A code this app doesn't know: plain words, and only Preview again or
    /// a retry of the read.
    Unrecorded,
    /// No answer came, or none this app can read.
    Unanswered,
}

impl Class {
    pub fn of(failure: &Failure) -> Self {
        match failure {
            Failure::Refused(refusal) => Self::of_refusal(refusal),
            Failure::Unanswered { .. } | Failure::Unreadable => Self::Unanswered,
        }
    }

    pub fn of_refusal(refusal: &Refusal) -> Self {
        match Refused::of(refusal) {
            Refused::GenerationUnavailable => Self::Expired,
            Refused::Busy => Self::Busy,
            Refused::NoApprovalKey => Self::SetupNeeded,
            Refused::NotConfirmed => Self::NotRun,
            Refused::NotBackedUp => Self::NotBackedUp,
            Refused::NotEnrolled => Self::NoAccount,
            Refused::NotProjectFolder => Self::NoBoundDestination,
            Refused::Unsupported => Self::Unsupported,
            Refused::Unrecorded => Self::Unrecorded,
        }
    }
}

/// One name of a preview's or a copy's list: a file's path in the folder,
/// and for a conflict the name the incoming file takes beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub copy: Option<String>,
}

impl Entry {
    fn of_names(names: Names) -> Vec<Self> {
        match names {
            Names::Paths(paths) => paths
                .into_iter()
                .map(|path| Self { path, copy: None })
                .collect(),
            Names::Conflicts(conflicts) => conflicts
                .into_iter()
                .map(|conflict| Self {
                    path: conflict.path,
                    copy: Some(conflict.copy),
                })
                .collect(),
        }
    }
}

/// The names `changes` gives of `list`, in engram's order: a preview's or
/// a copy's own, never another answer's.
pub fn entries(changes: &Changes, list: List) -> Vec<Entry> {
    let paths = |paths: &[String]| -> Vec<Entry> {
        paths
            .iter()
            .map(|path| Entry {
                path: path.clone(),
                copy: None,
            })
            .collect()
    };
    match list {
        List::NewFiles => paths(&changes.new_files),
        List::Updated => paths(&changes.updated),
        List::KeptLocal => paths(&changes.kept_local),
        List::Conflicts => changes
            .conflicts
            .iter()
            .map(|conflict| Entry {
                path: conflict.path.clone(),
                copy: Some(conflict.copy.clone()),
            })
            .collect(),
        List::RemovedOnSource => paths(&changes.removed_on_source),
        List::Skipped => paths(&changes.skipped),
    }
}

/// Why a page of a preview's list can't be taken as part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFault {
    /// The page is of another point than the preview.
    NewGeneration,
    /// A name already seen changed at its place, a conflict's incoming name
    /// included.
    Changed,
    /// The page names a file its list already named.
    Duplicate,
    /// The page's `next` was given before, or the page named nothing and
    /// still gave a further one.
    RepeatedCursor,
    /// The list ran past its count, or ended short of it.
    LengthDiffers,
    /// The page gave more names than a page holds.
    Oversized,
    /// The page couldn't be read, or lacked its list or `next`.
    Unreadable,
}

/// A list's pages, read one Show more press at a time from its start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Pages {
    entries: Vec<Entry>,
    paths: BTreeSet<String>,
    cursors: BTreeSet<String>,
    /// Where the next page starts: `None` before the first.
    after: Option<String>,
    done: bool,
    /// The read of the page out now.
    out: Option<u64>,
}

impl Pages {
    /// Takes `page` as the next of the sequence, checked against the
    /// preview's own names of the list (`first`, in engram's order) and its
    /// count. Pages carry no snapshot of the folder, so a change among names
    /// not yet seen can't be told and isn't claimed.
    fn take(
        &mut self,
        page: PreviewPage,
        generation: u64,
        first: &[Entry],
        count: u64,
    ) -> Result<(), PageFault> {
        if page.generation != generation {
            return Err(PageFault::NewGeneration);
        }
        let given = Entry::of_names(page.names);
        if given.len() > PREVIEW_PAGE as usize {
            return Err(PageFault::Oversized);
        }
        let advanced = !given.is_empty();
        for entry in given {
            if first
                .get(self.entries.len())
                .is_some_and(|seen| *seen != entry)
            {
                return Err(PageFault::Changed);
            }
            if !self.paths.insert(entry.path.clone()) {
                return Err(PageFault::Duplicate);
            }
            self.entries.push(entry);
        }
        let taken = self.entries.len() as u64;
        if taken > count {
            return Err(PageFault::LengthDiffers);
        }
        match page.next {
            None if taken == count => {
                self.done = true;
                Ok(())
            }
            None => Err(PageFault::LengthDiffers),
            Some(cursor) if !advanced || !self.cursors.insert(cursor.clone()) => {
                Err(PageFault::RepeatedCursor)
            }
            Some(cursor) => {
                self.after = Some(cursor);
                Ok(())
            }
        }
    }
}

/// One list of a preview: its count, the names the preview gave, and the
/// pages read since.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    list: List,
    count: u64,
    first: Vec<Entry>,
    pages: Option<Pages>,
}

/// A preview a review holds: the pair it was of, its answer, and the pages
/// of each list read since. Files only counted as unchanged have no list
/// and are never paged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Previewed {
    pub pair: Pair,
    pub changes: Changes,
    lists: Vec<Listed>,
}

impl Previewed {
    fn new(pair: Pair, changes: Changes) -> Self {
        let lists = List::ALL
            .iter()
            .map(|&list| Listed {
                list,
                count: changes.count(list),
                first: entries(&changes, list),
                pages: None,
            })
            .collect();
        Self {
            pair,
            changes,
            lists,
        }
    }

    /// The point the preview is of, which a copy after it brings: only a
    /// fresh preview's answer sets it.
    pub fn generation(&self) -> u64 {
        self.changes.generation
    }

    fn listed(&self, list: List) -> &Listed {
        self.lists
            .iter()
            .find(|listed| listed.list == list)
            .expect("a preview holds every list")
    }

    fn listed_mut(&mut self, list: List) -> &mut Listed {
        self.lists
            .iter_mut()
            .find(|listed| listed.list == list)
            .expect("a preview holds every list")
    }

    /// The names of `list` shown now, and its count, which stays the
    /// preview's however many names are shown: the pages read so far once
    /// Show more was pressed, the preview's own names before.
    pub fn shown(&self, list: List) -> (&[Entry], u64) {
        let listed = self.listed(list);
        match &listed.pages {
            Some(pages) if !pages.entries.is_empty() => (&pages.entries, listed.count),
            _ => (&listed.first, listed.count),
        }
    }

    /// A list waiting for a page is not necessarily complete.
    pub fn reading(&self, list: List) -> bool {
        self.listed(list)
            .pages
            .as_ref()
            .is_some_and(|pages| pages.out.is_some())
    }

    /// Whether Show more can read a further page of `list` now: it counts
    /// more names than the preview gave, its pages aren't complete, and
    /// none is out.
    pub fn more(&self, list: List) -> bool {
        let listed = self.listed(list);
        (listed.first.len() as u64) < listed.count
            && listed
                .pages
                .as_ref()
                .is_none_or(|pages| !pages.done && pages.out.is_none())
    }
}

/// Why a review can't go on as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A Preview press's roster read didn't match the source;
    /// [`RosterCheck::retry_read`] says whether reading it again is offered.
    Roster(RosterCheck),
    /// The roster matched the source to another backup id than the pinned
    /// point's or the saved pair's: the pin is dropped and no preview was
    /// sent.
    OtherBackupId,
    /// The preview of the pinned point answered another point: no review,
    /// no paging and no copy. Only a preview of the latest point goes on.
    PinMismatch,
    /// The point is no longer kept: only a preview of the latest point goes
    /// on.
    Expired,
    /// The preview was refused, or no answer could be read.
    Preview(Class),
    /// A page disagrees with the preview, so its list can't be shown as
    /// complete: a new preview is needed.
    Pages(PageFault),
    /// The review's computers or folders changed under it: it can't go on.
    Invalid(Invalid),
}

/// What ended a review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// A computer's pairing left the account's inventory, or another
    /// pairing took its place.
    Unpaired,
    /// A computer was paired again: its pairing's id changed.
    Repaired,
    /// The source folder was withdrawn or is no longer listed.
    SourceWithdrawn,
    /// The destination no longer lists the folder as the project's.
    DestinationGone,
    /// The destination no longer reports the refreshed pair as one pair of
    /// the same backup id: it is gone, two differing rows name it, or it
    /// names another backup id.
    PairChanged,
}

/// The point a review pinned: the generation its own backup returned, of
/// the source's backup id the selection roster matched.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pin {
    generation: u64,
    source: String,
}

/// The review's selection roster read, which gates the backup press.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Selection {
    Reading(u64),
    Read(RosterCheck),
}

/// The read a Preview press has out: its roster read, then the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Roster(u64),
    Preview {
        read: u64,
        pair: Pair,
        asked: Option<u64>,
    },
}

/// One window's Bring review of one choice: its roster reads, the point a
/// backup it ran pinned, its preview and the pages read of it. Every read
/// it starts is numbered, and an answer is taken only for the read it
/// answers, so a late or earlier answer changes nothing. The pin belongs to
/// the review alone: closing it, by Done, Back, Escape, closing the window
/// or leaving the page, drops it, and a review opened afterwards starts
/// with none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    id: u64,
    choice: Choice,
    /// Each paired computer of the choice as the review first saw it: its
    /// machine, fingerprint, and pairing id once known.
    pairings: Vec<(String, String, Option<String>)>,
    /// The source's binding last seen: a new one drops the pin.
    source_binding: Option<u64>,
    reads: u64,
    selection: Selection,
    pin: Option<Pin>,
    step: Option<Step>,
    preview: Option<Previewed>,
    stop: Option<Stop>,
}

impl Review {
    /// Opens review `id` of `choice`, as `computers` stand now. `id` is
    /// unique among every review of every window, and choosing another
    /// source or destination opens a new review. Returns it with the number
    /// of its selection roster read: `backup.computers` sent to the
    /// destination, whose answer gates the backup press.
    pub fn open(id: u64, choice: Choice, computers: &[Computer<'_>]) -> (Self, u64) {
        let pairings = [&choice.source.machine, &choice.destination.machine]
            .into_iter()
            .filter_map(|machine| match &find(computers, machine)?.seen {
                Seen::Paired(paired) => Some((
                    machine.clone(),
                    paired.fingerprint.clone(),
                    paired.pairing_id().map(str::to_owned),
                )),
                _ => None,
            })
            .collect();
        let source_binding = binding(computers, &choice.source.machine);
        let review = Self {
            id,
            choice,
            pairings,
            source_binding,
            reads: 1,
            selection: Selection::Reading(1),
            pin: None,
            step: None,
            preview: None,
            stop: None,
        };
        (review, 1)
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn choice(&self) -> &Choice {
        &self.choice
    }

    /// The generation a backup this review ran pinned: its next preview
    /// asks for that point.
    pub fn pin(&self) -> Option<u64> {
        self.pin.as_ref().map(|pin| pin.generation)
    }

    pub fn stop(&self) -> Option<&Stop> {
        self.stop.as_ref()
    }

    pub fn preview(&self) -> Option<&Previewed> {
        self.preview.as_ref()
    }

    /// A preview starts with the roster check, before the backup read.
    pub fn previewing(&self) -> bool {
        self.step.is_some()
    }

    /// What the selection roster read said, once it answered.
    pub fn selection(&self) -> Option<&RosterCheck> {
        match &self.selection {
            Selection::Read(check) => Some(check),
            Selection::Reading(_) => None,
        }
    }

    /// Where a backup of this choice is held against: a lost one there is
    /// shown in this review.
    pub fn run_target(&self) -> Target {
        Target::Run {
            source: self.choice.source.machine.clone(),
            project: self.choice.project.clone(),
        }
    }

    /// Where a copy of this choice is held against: a lost one there is
    /// shown in this review, whatever its source or point.
    pub fn bring_target(&self) -> Target {
        Target::Bring {
            project: self.choice.project.clone(),
            destination: self.choice.destination.machine.clone(),
            target_root: self.choice.destination.path.clone(),
        }
    }

    fn read(&mut self) -> u64 {
        self.reads += 1;
        self.reads
    }

    fn invalid(&self) -> bool {
        matches!(self.stop, Some(Stop::Invalid(_)))
    }

    fn roster_check(&self, result: Result<Vec<u8>, CallError>) -> RosterCheck {
        check_roster(
            &backup::roster(result),
            &self.choice.destination.machine,
            &self.choice.source.machine,
        )
    }

    /// The answer to selection read `read`. Returns whether it was that
    /// read's.
    pub fn selection_answered(&mut self, read: u64, result: Result<Vec<u8>, CallError>) -> bool {
        if self.selection != Selection::Reading(read) {
            return false;
        }
        self.selection = Selection::Read(self.roster_check(result));
        true
    }

    /// Reads the selection roster again, when its last answer offers that
    /// (or after an observed enrollment or link change, which the app
    /// reports by calling this whatever the answer). Returns the new read's
    /// number.
    pub fn read_selection_again(&mut self) -> Option<u64> {
        if self.invalid() {
            return None;
        }
        let read = self.read();
        self.selection = Selection::Reading(read);
        Some(read)
    }

    /// Whether the backup press is enabled: the selection roster matched
    /// the source.
    pub fn backup_ready(&self) -> bool {
        !self.invalid() && matches!(self.selection, Selection::Read(RosterCheck::Matched { .. }))
    }

    /// The receipt of a backup this review pressed. Its point is pinned
    /// only when the run is of the source the selection roster matched and
    /// backed up the exact source folder. Otherwise the result is shown, any
    /// pin is dropped, and the next preview is of the latest point, as the
    /// person chooses it. Any earlier preview is of an older point and goes.
    /// Returns whether the point was pinned.
    pub fn ran(&mut self, run: &ProjectRun) -> bool {
        self.preview = None;
        self.step = None;
        if self.invalid() {
            self.pin = None;
            return false;
        }
        self.stop = None;
        let matched = match &self.selection {
            Selection::Read(RosterCheck::Matched { source }) => Some(source),
            _ => None,
        };
        let ours = matched
            .filter(|source| {
                **source == run.computer.id
                    && run
                        .folders
                        .iter()
                        .any(|folder| folder.path == self.choice.source.path)
            })
            .cloned();
        self.pin = ours.map(|source| Pin {
            generation: run.generation,
            source,
        });
        self.pin.is_some()
    }

    /// A Preview press: of the latest point when `latest`, which drops the
    /// pin, or else of the pinned point when there is one. It reads the
    /// destination's roster first, and nothing is previewed before that
    /// answers. Returns the roster read's number, or `None` when the review
    /// can't preview: it is invalid, or its pinned preview answered another
    /// point and only a preview of the latest point goes on.
    pub fn press_preview(&mut self, latest: bool) -> Option<u64> {
        if self.invalid() || (!latest && self.stop == Some(Stop::PinMismatch)) {
            return None;
        }
        if latest {
            self.pin = None;
        }
        self.preview = None;
        self.stop = None;
        let read = self.read();
        self.step = Some(Step::Roster(read));
        Some(read)
    }

    /// The answer to a Preview press's roster read `read`. When it matches
    /// the source, to the pin's backup id when pinned and to a saved pair's
    /// when refreshing one, returns the preview's read number and request,
    /// which names `generation` only when pinned. Otherwise the review
    /// stops and says why, and the pin is dropped unless the read only
    /// failed and can be tried again.
    pub fn preview_roster_answered(
        &mut self,
        read: u64,
        result: Result<Vec<u8>, CallError>,
    ) -> Option<(u64, Request)> {
        if self.step != Some(Step::Roster(read)) {
            return None;
        }
        self.step = None;
        let source = match self.roster_check(result) {
            RosterCheck::Matched { source } => source,
            check => {
                if check != RosterCheck::ReadFailed {
                    self.pin = None;
                }
                self.stop = Some(Stop::Roster(check));
                return None;
            }
        };
        let pinned_other = self.pin.as_ref().is_some_and(|pin| pin.source != source);
        let saved_other =
            matches!(&self.choice.kind, Kind::Refresh(saved) if saved.from.computer != source);
        if pinned_other || saved_other {
            self.pin = None;
            self.stop = Some(Stop::OtherBackupId);
            return None;
        }
        let pair = Pair {
            project_id: self.choice.project.clone(),
            from: Source {
                computer: source,
                path: self.choice.source.path.clone(),
            },
            target_root: self.choice.destination.path.clone(),
        };
        let asked = self.pin();
        let request = pair.preview(asked);
        let read = self.read();
        self.step = Some(Step::Preview { read, pair, asked });
        Some((read, request))
    }

    /// The answer to preview read `read`. A pinned preview that answers
    /// another point than the pin makes no review, and `generation_unavailable`
    /// drops the pin. Returns whether it was that read's.
    pub fn previewed(&mut self, read: u64, result: Result<Vec<u8>, CallError>) -> bool {
        if !matches!(self.step, Some(Step::Preview { read: out, .. }) if out == read) {
            return false;
        }
        let Some(Step::Preview { pair, asked, .. }) = self.step.take() else {
            return false;
        };
        match project_files::previewed(result) {
            Ok(changes) if asked.is_some_and(|pin| pin != changes.generation) => {
                self.stop = Some(Stop::PinMismatch);
            }
            Ok(changes) => self.preview = Some(Previewed::new(pair, changes)),
            Err(failure) => match Class::of(&failure) {
                Class::Expired => {
                    self.pin = None;
                    self.stop = Some(Stop::Expired);
                }
                class => self.stop = Some(Stop::Preview(class)),
            },
        }
        true
    }

    /// A Show more press on `list`: the next page of its own sequence,
    /// which starts without `after` and goes on from each page's `next`, at
    /// the preview's point. Returns the page read's number and request, or
    /// `None` when the list has no further page to read now.
    pub fn show_more(&mut self, list: List) -> Option<(u64, Request)> {
        if self.stop.is_some() || !self.preview.as_ref()?.more(list) {
            return None;
        }
        let read = self.read();
        let preview = self.preview.as_mut()?;
        let generation = preview.generation();
        let pair = preview.pair.clone();
        let pages = preview
            .listed_mut(list)
            .pages
            .get_or_insert_with(Pages::default);
        pages.out = Some(read);
        Some((
            read,
            pair.preview_page(generation, list, pages.after.as_deref()),
        ))
    }

    /// The answer to page read `read`. A page that disagrees with the
    /// preview stops the review, and a new preview is needed; one that only
    /// failed to arrive can be asked for again. Returns whether it was that
    /// read's.
    pub fn page_answered(&mut self, read: u64, result: Result<Vec<u8>, CallError>) -> bool {
        let Some(preview) = self.preview.as_mut() else {
            return false;
        };
        let generation = preview.generation();
        let Some(listed) = preview.lists.iter_mut().find(|listed| {
            listed
                .pages
                .as_ref()
                .is_some_and(|pages| pages.out == Some(read))
        }) else {
            return false;
        };
        let list = listed.list;
        let Some(pages) = listed.pages.as_mut() else {
            return false;
        };
        pages.out = None;
        let stop = match project_files::page(result, list) {
            Ok(page) => pages
                .take(page, generation, &listed.first, listed.count)
                .err()
                .map(Stop::Pages),
            Err(Failure::Unreadable) => Some(Stop::Pages(PageFault::Unreadable)),
            Err(failure) if Class::of(&failure) == Class::Expired => {
                self.pin = None;
                Some(Stop::Expired)
            }
            Err(_) => None,
        };
        if let Some(stop) = stop {
            self.preview = None;
            self.stop = Some(stop);
        }
        true
    }

    /// Holds the review to how `computers` and `marks` stand now. A source
    /// binding other than the one last seen drops the pin. A computer
    /// unpaired or paired again, a source folder withdrawn or no longer
    /// listed, a destination folder no longer listed, or a refreshed pair
    /// the destination no longer reports as one pair of the same backup id,
    /// ends the review: it can't preview, page or copy again, and the
    /// withdrawn path never comes back to it. A refreshed pair the
    /// destination reports again, after a copy through it, is kept as now
    /// reported. A computer that is only away or reconnecting changes
    /// nothing. Returns whether the review changed.
    pub fn observe(&mut self, computers: &[Computer<'_>], marks: &Marks) -> bool {
        if self.invalid() {
            return false;
        }
        let mut changed = false;
        if let Some(now) = binding(computers, &self.choice.source.machine)
            && self.source_binding != Some(now)
        {
            if self.source_binding.is_some() && self.pin.take().is_some() {
                changed = true;
            }
            self.source_binding = Some(now);
        }
        match self.checked_pair(computers, marks) {
            Err(why) => {
                self.pin = None;
                self.step = None;
                self.preview = None;
                self.stop = Some(Stop::Invalid(why));
                return true;
            }
            Ok(Some(now)) if matches!(&self.choice.kind, Kind::Refresh(held) if **held != *now) => {
                self.choice.kind = Kind::Refresh(Box::new(now.clone()));
                changed = true;
            }
            _ => {}
        }
        changed
    }

    /// The pair a refresh review chose, as the destination reports it now:
    /// `Ok(None)` for a first copy, or while the destination hasn't
    /// answered. An error when it no longer reports exactly one such pair of
    /// the same backup id.
    fn pair_now<'c>(&self, computers: &[Computer<'c>]) -> Result<Option<&'c SavedPair>, Invalid> {
        let Kind::Refresh(chosen) = &self.choice.kind else {
            return Ok(None);
        };
        let Some(saved) =
            find(computers, &self.choice.destination.machine).and_then(|computer| computer.saved)
        else {
            return Ok(None);
        };
        match reported(
            Some(saved),
            &self.choice.source.machine,
            &self.choice.source.path,
            &self.choice.destination.path,
        ) {
            Some(now) if now.from.computer == chosen.from.computer => Ok(Some(now)),
            _ => Err(Invalid::PairChanged),
        }
    }

    fn checked_pair<'c>(
        &mut self,
        computers: &[Computer<'c>],
        marks: &Marks,
    ) -> Result<Option<&'c SavedPair>, Invalid> {
        for (machine, fingerprint, pairing_id) in &mut self.pairings {
            let Some(computer) = find(computers, machine) else {
                continue;
            };
            let Seen::Paired(paired) = &computer.seen else {
                return Err(Invalid::Unpaired);
            };
            if paired.fingerprint != *fingerprint {
                return Err(Invalid::Unpaired);
            }
            match (pairing_id.as_deref(), paired.pairing_id()) {
                (Some(then), Some(now)) if then != now => return Err(Invalid::Repaired),
                (None, Some(now)) => *pairing_id = Some(now.to_owned()),
                _ => {}
            }
        }
        let choice = &self.choice;
        let source = find(computers, &choice.source.machine);
        let withdrawn = marks.covers(&choice.source.machine, &choice.project, &choice.source.path)
            || source.is_some_and(|computer| {
                computer.source_state(&choice.project, Some(choice.source.path.as_str()), marks)
                    == SourceState::Blocked
            });
        if withdrawn {
            return Err(Invalid::SourceWithdrawn);
        }
        let destination = find(computers, &choice.destination.machine);
        if destination.is_some_and(|computer| computer.seen == Seen::Unpaired) {
            return Err(Invalid::Unpaired);
        }
        if destination
            .and_then(|computer| computer.listing)
            .is_some_and(|listing| !lists(listing, &choice.project, &choice.destination.path))
        {
            return Err(Invalid::DestinationGone);
        }
        self.pair_now(computers)
    }

    /// The backup the backup press sends now: of every folder of the
    /// project the source lists now, under the selection roster's match.
    /// `None` until that roster matched, or while the source's listing
    /// isn't current or doesn't hold the chosen folder.
    pub fn run_write(&self, computers: &[Computer<'_>]) -> Option<NewWrite> {
        let Selection::Read(RosterCheck::Matched { source: backup_id }) = &self.selection else {
            return None;
        };
        if self.invalid() {
            return None;
        }
        let choice = &self.choice;
        let folders: BTreeSet<String> = listed_paths(
            find(computers, &choice.source.machine)?.listing?,
            &choice.project,
        )
        .into_iter()
        .collect();
        if !folders.contains(&choice.source.path) {
            return None;
        }
        let endpoints = endpoints(
            computers,
            &[
                (choice.source.machine.as_str(), &[Role::RequestTarget][..]),
                (
                    choice.destination.machine.as_str(),
                    &[Role::RosterDestination][..],
                ),
            ],
        )?;
        Some(NewWrite {
            write: Write::Run {
                project: choice.project.clone(),
                folders,
            },
            source: choice.source.machine.clone(),
            source_backup_id: backup_id.clone(),
            destination: choice.destination.machine.clone(),
            endpoints,
        })
    }

    /// The copy a Bring files or Refresh press sends now: the preview's own
    /// pair and point, never a saved pair's point or a backup's. `None`
    /// while the review has no preview it can act on, while a first copy's
    /// source doesn't list its folder, or while the destination doesn't
    /// report a refreshed pair as one pair of the same backup id.
    pub fn bring_write(&self, computers: &[Computer<'_>], marks: &Marks) -> Option<NewWrite> {
        if self.stop.is_some() || self.step.is_some() {
            return None;
        }
        let preview = self.preview.as_ref()?;
        let choice = &self.choice;
        let refresh = matches!(choice.kind, Kind::Refresh(_));
        if refresh && !matches!(self.pair_now(computers), Ok(Some(_))) {
            return None;
        }
        if !refresh
            && find(computers, &choice.source.machine)?.source_state(
                &choice.project,
                Some(choice.source.path.as_str()),
                marks,
            ) != SourceState::Online
        {
            return None;
        }
        let endpoints = endpoints(
            computers,
            &[
                (
                    choice.destination.machine.as_str(),
                    &[Role::RequestTarget, Role::RosterDestination][..],
                ),
                (choice.source.machine.as_str(), &[Role::BringSource][..]),
            ],
        )?;
        Some(NewWrite {
            write: Write::Bring {
                pair: preview.pair.clone(),
                generation: preview.generation(),
                refresh,
            },
            source: choice.source.machine.clone(),
            source_backup_id: preview.pair.from.computer.clone(),
            destination: choice.destination.machine.clone(),
            endpoints,
        })
    }

    /// Whether this review, which pressed `write` and saw it settle with a
    /// refusal that leaves a review valid, still holds what that write
    /// needs, so it can be pressed again with a new key: for a copy, a
    /// preview of the write's own pair and point; for a backup, the same
    /// project and folder set under a matched selection roster. A review
    /// without that needs a fresh preview, or a fresh roster, first.
    pub fn still_holds(&self, write: &Write, computers: &[Computer<'_>]) -> bool {
        match write {
            Write::Bring {
                pair, generation, ..
            } => {
                self.stop.is_none()
                    && self.preview.as_ref().is_some_and(|preview| {
                        preview.pair == *pair && preview.generation() == *generation
                    })
            }
            Write::Run { .. } => self
                .run_write(computers)
                .is_some_and(|now| now.write == *write),
        }
    }

    /// What the backup press authorizes: a backup of exactly this review's
    /// project on its source, over the source's link and catalog as
    /// observed now and with its folders as listed now. A sibling folder
    /// added or removed, or the source's link or catalog replaced, between
    /// the press being drawn and dispatched, makes another operation, so the
    /// press acts on nothing.
    pub fn run_operation(&self, computers: &[Computer<'_>]) -> Option<Operation> {
        let new = self.run_write(computers)?;
        let Write::Run { folders, .. } = &new.write else {
            return None;
        };
        let id = self.id.to_string();
        let revision = revision(computers, &new.source);
        let mut parts = vec![
            id.as_str(),
            self.choice.project.as_str(),
            new.source.as_str(),
            new.source_backup_id.as_str(),
            new.destination.as_str(),
            revision.as_str(),
        ];
        parts.extend(folders.iter().map(String::as_str));
        Some(Operation {
            kind: Op::BackupProjectRun.name(),
            target: joined(parts),
            choice: String::new(),
        })
    }

    /// What a Bring files or Refresh press authorizes: a copy of exactly
    /// this review's preview, its pair and point, between the two computers'
    /// pairings, links and catalogs as observed now. A press drawn on an
    /// earlier review, or before either computer's link, catalog or pairing
    /// changed, acts on nothing, even when the same names and paths are
    /// shown again.
    pub fn bring_operation(&self, computers: &[Computer<'_>], marks: &Marks) -> Option<Operation> {
        let new = self.bring_write(computers, marks)?;
        let Write::Bring {
            pair,
            generation,
            refresh,
        } = &new.write
        else {
            return None;
        };
        let id = self.id.to_string();
        let generation = generation.to_string();
        let kind = if *refresh { "refresh" } else { "first" };
        let source = revision(computers, &new.source);
        let destination = revision(computers, &new.destination);
        let pairings: Vec<String> = new
            .endpoints
            .iter()
            .map(|endpoint| {
                joined([
                    endpoint.machine.as_str(),
                    endpoint.fingerprint.as_str(),
                    endpoint.pairing_id.as_deref().unwrap_or_default(),
                ])
            })
            .collect();
        let mut parts = vec![
            id.as_str(),
            pair.project_id.as_str(),
            new.source.as_str(),
            pair.from.computer.as_str(),
            pair.from.path.as_str(),
            new.destination.as_str(),
            pair.target_root.as_str(),
            generation.as_str(),
            kind,
            source.as_str(),
            destination.as_str(),
        ];
        parts.extend(pairings.iter().map(String::as_str));
        Some(Operation {
            kind: Op::ProjectFilesBring.name(),
            target: joined(parts),
            choice: kind.into(),
        })
    }
}

/// The binding of `machine`'s current link, when it is a paired computer
/// with one.
fn binding(computers: &[Computer<'_>], machine: &str) -> Option<u64> {
    match &find(computers, machine)?.seen {
        Seen::Paired(paired) => paired.link.map(|link| link.binding),
        _ => None,
    }
}

/// A paired computer's link and catalog as observed now, as text for an
/// operation: empty for this computer.
fn revision(computers: &[Computer<'_>], machine: &str) -> String {
    match find(computers, machine).map(|computer| &computer.seen) {
        Some(Seen::Paired(paired)) => match paired.link {
            Some(link) => match link.catalog {
                Some(catalog) => format!("{}/{}", link.binding, catalog.receipt),
                None => link.binding.to_string(),
            },
            None => "away".into(),
        },
        _ => String::new(),
    }
}

/// Joins an operation's parts so that no two lists of parts give the same
/// text.
fn joined<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .map(|part| format!("{}:{part}", part.len()))
        .collect()
}

/// The paired computers of a write, each with its roles, as they are now.
/// This computer records nothing. `None` when a computer can't be told
/// apart or is no longer paired.
fn endpoints(computers: &[Computer<'_>], roles: &[(&str, &[Role])]) -> Option<Vec<Endpoint>> {
    let mut endpoints = Vec::new();
    for (machine, roles) in roles {
        match &find(computers, machine)?.seen {
            Seen::Here => {}
            Seen::Unpaired => return None,
            Seen::Paired(paired) => endpoints.push(Endpoint {
                machine: (*machine).to_owned(),
                roles: roles.iter().copied().collect(),
                fingerprint: paired.fingerprint.clone(),
                pairing_id: paired.pairing_id().map(str::to_owned),
            }),
        }
    }
    Some(endpoints)
}

/// What one of the two writes is held against: while a record holds a
/// target, no other dispatch reaches it from any window.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    /// A backup of `project` on the computer `source`.
    Run { source: String, project: String },
    /// A copy into the folder `target_root` of `project` on the computer
    /// `destination`.
    Bring {
        project: String,
        destination: String,
        target_root: String,
    },
}

/// What part a paired computer plays in a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// The computer the write is sent to: a copy's destination, a backup's
    /// source.
    RequestTarget,
    /// The computer a copy brings from.
    BringSource,
    /// The computer whose roster matched the source, and which a Try again
    /// reads the roster from: a copy's destination, and the destination a
    /// backup was reviewed for.
    RosterDestination,
}

/// A paired computer of a write, as it was when the write was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub machine: String,
    pub roles: BTreeSet<Role>,
    pub fingerprint: String,
    /// The pairing's id then; `None` when it wasn't known then, and such a
    /// write is never tried again.
    pub pairing_id: Option<String>,
}

/// One of the two writes, with its exact parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// A backup of every bound folder of `project` on the source: the set
    /// of its folders when it was pressed.
    Run {
        project: String,
        folders: BTreeSet<String>,
    },
    /// A copy of the point `generation` a preview gave, through `pair`.
    /// `refresh` when the pair is one the destination reported, rather than
    /// a first copy.
    Bring {
        pair: Pair,
        generation: u64,
        refresh: bool,
    },
}

impl Write {
    pub fn op(&self) -> Op {
        match self {
            Self::Run { .. } => Op::BackupProjectRun,
            Self::Bring { .. } => Op::ProjectFilesBring,
        }
    }
}

/// A write a press is about to send, as its review built it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWrite {
    pub write: Write,
    /// The source computer by machine id.
    pub source: String,
    /// The source's backup id, as the destination's roster matched it.
    pub source_backup_id: String,
    /// The destination whose roster matched the source: the computer a copy
    /// is sent to.
    pub destination: String,
    /// Each paired computer of the write; this computer is never one.
    pub endpoints: Vec<Endpoint>,
}

impl NewWrite {
    pub fn target(&self) -> Target {
        match &self.write {
            Write::Run { project, .. } => Target::Run {
                source: self.source.clone(),
                project: project.clone(),
            },
            Write::Bring { pair, .. } => Target::Bring {
                project: pair.project_id.clone(),
                destination: self.destination.clone(),
                target_root: pair.target_root.clone(),
            },
        }
    }
}

/// One attempt of one record. Replies, roster answers and presses carry it,
/// and each acts only while it is still its record's current attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// Numbers the record among every record made, so a reply to an
    /// earlier record never reaches a later one for the same target.
    pub record: u64,
    pub number: u32,
}

/// The review that pressed an attempt, and its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub window: u64,
    pub review: u64,
}

/// Where a record's current attempt stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// A Try again's roster read is out: nothing has been sent.
    Checking,
    /// The write was dispatched and may have left.
    Out,
    /// No answer that settles it came: the record keeps its key, and only
    /// Try again on it sends to its target again.
    Lost,
}

/// One write, held app-wide against its target from its press until it is
/// released. Its key, made once, goes with every attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    serial: u64,
    key: String,
    new: NewWrite,
    attempt: u32,
    owner: Owner,
    state: State,
    /// A terminal event came while the attempt was out: its own decoded
    /// answer still settles it, and any other end releases it.
    retired: bool,
}

impl Record {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn write(&self) -> &Write {
        &self.new.write
    }

    /// The source computer by machine id.
    pub fn source(&self) -> &str {
        &self.new.source
    }

    pub fn source_backup_id(&self) -> &str {
        &self.new.source_backup_id
    }

    /// The destination whose roster matched the source.
    pub fn roster_destination(&self) -> &str {
        &self.new.destination
    }

    pub fn endpoints(&self) -> &[Endpoint] {
        &self.new.endpoints
    }

    pub fn attempt(&self) -> Attempt {
        Attempt {
            record: self.serial,
            number: self.attempt,
        }
    }

    pub fn owner(&self) -> Owner {
        self.owner
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn retired(&self) -> bool {
        self.retired
    }

    pub fn target(&self) -> Target {
        self.new.target()
    }

    /// The computer the write is sent to.
    pub fn request_target(&self) -> &str {
        match self.new.write {
            Write::Run { .. } => &self.new.source,
            Write::Bring { .. } => &self.new.destination,
        }
    }

    /// The write's request, with the record's one key.
    pub fn request(&self) -> Request {
        match &self.new.write {
            Write::Run { project, .. } => project_files::project_run(project, &self.key),
            Write::Bring {
                pair, generation, ..
            } => pair.bring(*generation, &self.key),
        }
    }

    /// What a Try again press drawn on this record now authorizes: its next
    /// attempt, and nothing once another press, an answer or the exit has
    /// moved the record on.
    pub fn try_again_operation(&self) -> Operation {
        let serial = self.serial.to_string();
        let attempt = self.attempt.to_string();
        Operation {
            kind: self.new.write.op().name(),
            target: joined([serial.as_str(), attempt.as_str(), self.key.as_str()]),
            choice: "try again".into(),
        }
    }
}

/// How an attempt ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// It never left. A first attempt or a retired one is released; a Try
    /// again's attempt returns to lost with the same key (`held`).
    NotSent { held: bool },
    /// The backup's receipt: a well-formed one is success, whatever point
    /// it names.
    Ran(ProjectRun),
    /// The copy's receipt, of the request's own point.
    Brought(Changes),
    /// engram refused it: any decoded error frame, a code this app knows or
    /// not, a missing module or an unknown method alike.
    Refused(Refusal),
    /// No answer that settles it: no answer in time, the transport lost,
    /// one this app can't read, or a copy's receipt of another point.
    /// `held` when the record stays lost with its key; a retired attempt's
    /// record is released instead, with no Try again.
    Lost { held: bool },
}

/// An attempt's end, for the review that pressed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settlement {
    pub target: Target,
    pub attempt: Attempt,
    /// The review that pressed the attempt: only it shows the end, and only
    /// while it is open. Every other review sees only the target clear and
    /// the data read again.
    pub owner: Owner,
    pub write: Write,
    pub end: End,
}

impl Settlement {
    /// Whether the record was released: its target is free again, and the
    /// data the write touched is read again.
    pub fn released(&self) -> bool {
        !matches!(
            self.end,
            End::NotSent { held: true } | End::Lost { held: true }
        )
    }
}

/// What a Try again's roster answer leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RosterStep {
    /// The roster still matches the source: send the write, through the
    /// last check, under the record's key.
    Send,
    /// The read failed or was incomplete: back to lost with the same key,
    /// with nothing sent.
    Lost,
    /// The roster no longer matches the source: the record is released
    /// with nothing sent.
    Released,
}

/// Whether Try again may be pressed on a lost record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Ready,
    /// Disabled for now, with the record held: a computer reconnecting or
    /// not sharing what it needs yet, a pairing id not yet read over its
    /// latest link, a first copy's source not listing its folder, or a
    /// saved pair the destination doesn't report now.
    Waiting,
    /// Only the exit is offered: a pairing id wasn't known when the write
    /// was sent, so the pairing can't be shown to be the same one.
    ExitOnly,
    /// A terminal event: the record is released when nothing of it may be
    /// out, and its attempt retired otherwise.
    Ended(Ended),
}

/// A terminal event for a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// A recorded computer's pairing was seen absent from the account's
    /// paired inventory.
    Unpaired,
    /// A recorded computer was paired again: its pairing id changed, even
    /// with the same fingerprint.
    Repaired,
    /// The computer the write goes to withdrew the write's offer.
    OfferWithdrawn,
    /// A withdrawal mark covers the copy's source path.
    PathWithdrawn,
    /// The backup's source now holds another set of the project's folders.
    FoldersChanged,
}

/// What the app observes now, as the write rules ask about it.
pub trait Sight {
    /// The computer of the account's paired inventory whose pairing has
    /// `fingerprint`, as observed now; `None` when the inventory doesn't
    /// list it.
    fn paired(&self, fingerprint: &str) -> Option<Paired>;
    /// The computer `machine`'s listing of projects while it is current
    /// (see [`Computer::listing`]).
    fn listing(&self, machine: &str) -> Option<&Listing>;
    /// The pairs `destination`'s latest `project_files.sources` read gave
    /// for `project`; `None` until one answered.
    fn saved(&self, destination: &str, project: &str) -> Option<&[SavedPair]>;
}

/// Whether a write's error proves it never left: refused before it was
/// handed over (by the app's last check, a missing offer or a replaced
/// link), or not forwarded, as the transport proves. Any other error may
/// have left.
fn not_sent(error: &CallError) -> bool {
    match error {
        CallError::NotSent(source) => {
            source.is::<DetailsUnavailable>() || !crate::wire::maybe_sent(error)
        }
        _ => false,
    }
}

/// Whether Try again may be pressed on `record` as things stand now. Every
/// terminal event is looked for before anything temporary.
fn eligibility(record: &Record, sight: &impl Sight, marks: &Marks) -> Eligibility {
    let new = &record.new;
    let mut waiting = false;
    let mut exit_only = false;
    for endpoint in &new.endpoints {
        let Some(now) = sight.paired(&endpoint.fingerprint) else {
            return Eligibility::Ended(Ended::Unpaired);
        };
        match (endpoint.pairing_id.as_deref(), now.pairing_id()) {
            (Some(then), Some(now)) if then != now => return Eligibility::Ended(Ended::Repaired),
            (None, _) => exit_only = true,
            (_, None) => waiting = true,
            _ => {}
        }
        if endpoint.roles.contains(&Role::RequestTarget) {
            match now.reach(new.write.op()) {
                Reach::Ready => {}
                Reach::Waiting => waiting = true,
                Reach::Withdrawn => return Eligibility::Ended(Ended::OfferWithdrawn),
            }
        } else if endpoint.roles.contains(&Role::RosterDestination)
            && now.reach(Op::BackupComputers) != Reach::Ready
        {
            waiting = true;
        }
    }
    match &new.write {
        Write::Bring { pair, refresh, .. } => {
            if marks.covers(&new.source, &pair.project_id, &pair.from.path) {
                return Eligibility::Ended(Ended::PathWithdrawn);
            }
            let source_ready = if *refresh {
                reported(
                    sight.saved(&new.destination, &pair.project_id),
                    &new.source,
                    &pair.from.path,
                    &pair.target_root,
                )
                .is_some_and(|row| row.from.computer == pair.from.computer)
            } else {
                sight
                    .listing(&new.source)
                    .is_some_and(|listing| lists(listing, &pair.project_id, &pair.from.path))
            };
            waiting |= !source_ready;
        }
        Write::Run { project, folders } => match sight.listing(&new.source) {
            Some(listing) => {
                let now: BTreeSet<String> = listed_paths(listing, project).into_iter().collect();
                if now != *folders {
                    return Eligibility::Ended(Ended::FoldersChanged);
                }
            }
            None => waiting = true,
        },
    }
    if exit_only {
        Eligibility::ExitOnly
    } else if waiting {
        Eligibility::Waiting
    } else {
        Eligibility::Ready
    }
}

/// Every record of the two writes, app-wide, by target. Records live in
/// memory only: no key, path or pending copy is written to disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    held: BTreeMap<Target, Record>,
    serial: u64,
}

impl Records {
    pub fn get(&self, target: &Target) -> Option<&Record> {
        self.held.get(target)
    }

    /// Whether a record holds `target`: no new write reaches it then.
    pub fn holds(&self, target: &Target) -> bool {
        self.held.contains_key(target)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Record> {
        self.held.values()
    }

    /// The record whose current attempt is `attempt`.
    pub fn of(&self, attempt: Attempt) -> Option<&Record> {
        self.held
            .values()
            .find(|record| record.attempt() == attempt)
    }

    fn target_of(&self, attempt: Attempt, state: State) -> Option<Target> {
        self.held
            .iter()
            .find(|(_, record)| record.attempt() == attempt && record.state == state)
            .map(|(target, _)| target.clone())
    }

    /// A press of a new write: a record with a new key, its first attempt
    /// out and owned by `owner`. `None`, and nothing is sent, while a record
    /// holds its target.
    pub fn press(&mut self, new: NewWrite, owner: Owner) -> Option<Attempt> {
        let target = new.target();
        if self.held.contains_key(&target) {
            return None;
        }
        self.serial += 1;
        let record = Record {
            serial: self.serial,
            key: outbox::new_id(),
            new,
            attempt: 1,
            owner,
            state: State::Out,
            retired: false,
        };
        let attempt = record.attempt();
        self.held.insert(target, record);
        Some(attempt)
    }

    /// The record's part of the last check before `attempt`'s write is
    /// handed over: it must still be its record's current attempt, out, and
    /// not retired. The app adds its own: the selected link, its catalog
    /// and offer, and the owning review.
    pub fn may_send(&self, attempt: Attempt) -> bool {
        self.of(attempt)
            .is_some_and(|record| record.state == State::Out && !record.retired)
    }

    /// The answer to `attempt`'s write, as the transport handed it over. An
    /// answer to any other attempt, or to one no longer out, settles
    /// nothing and is shown nowhere.
    pub fn answered(
        &mut self,
        attempt: Attempt,
        result: Result<Vec<u8>, CallError>,
    ) -> Option<Settlement> {
        let target = self.target_of(attempt, State::Out)?;
        let record = self.held.get_mut(&target)?;
        let held = !record.retired;
        let end = match result {
            Err(error) if not_sent(&error) => End::NotSent {
                held: held && record.attempt > 1,
            },
            Err(CallError::Module(body)) => End::Refused(Refusal {
                code: body.code,
                message: body.message,
                detail: body.detail,
            }),
            Err(_) => End::Lost { held },
            Ok(bytes) => match &record.new.write {
                Write::Run { .. } => match project_files::run(Ok(bytes)) {
                    Ok(run) => End::Ran(run),
                    Err(_) => End::Lost { held },
                },
                Write::Bring { generation, .. } => match project_files::brought(Ok(bytes)) {
                    Ok(changes) if changes.generation == *generation => End::Brought(changes),
                    _ => End::Lost { held },
                },
            },
        };
        let settlement = Settlement {
            target,
            attempt,
            owner: record.owner,
            write: record.new.write.clone(),
            end,
        };
        if settlement.released() {
            self.held.remove(&settlement.target);
        } else {
            record.state = State::Lost;
        }
        Some(settlement)
    }

    /// Whether Try again may be pressed on the record at `target`.
    pub fn eligibility(
        &self,
        target: &Target,
        sight: &impl Sight,
        marks: &Marks,
    ) -> Option<Eligibility> {
        self.held
            .get(target)
            .map(|record| eligibility(record, sight, marks))
    }

    /// A Try again press, drawn for the lost attempt `drawn`. When that is
    /// still its record's current attempt, still lost, and Try again is
    /// eligible now, the record moves to out under the next attempt, owned
    /// by `owner`, and the new attempt is returned. Its first step reads the
    /// roster of the record's roster destination (`backup.computers`), and
    /// nothing else is sent until that answers. A press drawn for an earlier
    /// attempt or record does nothing.
    pub fn try_again(
        &mut self,
        drawn: Attempt,
        owner: Owner,
        sight: &impl Sight,
        marks: &Marks,
    ) -> Option<Attempt> {
        let target = self.target_of(drawn, State::Lost)?;
        let record = self.held.get_mut(&target)?;
        if eligibility(record, sight, marks) != Eligibility::Ready {
            return None;
        }
        record.attempt += 1;
        record.state = State::Checking;
        record.owner = owner;
        Some(record.attempt())
    }

    /// The answer to the roster read of Try again's `attempt`. A roster
    /// that matches the record's source backup id to its source machine
    /// lets the write go, with the stored key and parameters; the pressing
    /// review's own roster never counts. An answer after the exit, or for an
    /// earlier attempt, does nothing.
    pub fn roster_answered(
        &mut self,
        attempt: Attempt,
        result: Result<Vec<u8>, CallError>,
    ) -> Option<RosterStep> {
        let target = self.target_of(attempt, State::Checking)?;
        let record = self.held.get_mut(&target)?;
        let check = check_roster(
            &backup::roster(result),
            &record.new.destination,
            &record.new.source,
        );
        Some(match check {
            RosterCheck::Matched { source } if source == record.new.source_backup_id => {
                record.state = State::Out;
                RosterStep::Send
            }
            RosterCheck::ReadFailed | RosterCheck::Unsupported => {
                record.state = State::Lost;
                RosterStep::Lost
            }
            RosterCheck::Matched { .. } | RosterCheck::NoAccount | RosterCheck::NotInAccount => {
                self.held.remove(&target);
                RosterStep::Released
            }
        })
    }

    /// The exit of a lost record, drawn for the attempt `drawn`: it releases
    /// the record while that is still its current attempt and lost. Returns
    /// whether it did.
    pub fn exit(&mut self, drawn: Attempt) -> bool {
        match self.target_of(drawn, State::Lost) {
            Some(target) => self.held.remove(&target).is_some(),
            None => false,
        }
    }

    /// Holds every record to what the app observes now. A copy's source
    /// whose current listing lacks its path is marked withdrawn there. Each
    /// terminal event releases a record with nothing out and retires an
    /// attempt that may have left. Returns the targets released.
    pub fn observe(&mut self, sight: &impl Sight, marks: &mut Marks) -> Vec<Target> {
        for record in self.held.values() {
            if let Write::Bring { pair, .. } = &record.new.write
                && let Some(listing) = sight.listing(&record.new.source)
                && !lists(listing, &pair.project_id, &pair.from.path)
            {
                marks.path_withdrawn(&record.new.source, &pair.project_id, &pair.from.path);
            }
        }
        let ended: Vec<Target> = self
            .held
            .iter()
            .filter(|(_, record)| {
                matches!(eligibility(record, sight, marks), Eligibility::Ended(_))
            })
            .map(|(target, _)| target.clone())
            .collect();
        ended
            .into_iter()
            .filter(|target| self.end(target))
            .collect()
    }

    /// The account was reloaded or signed out: a terminal event for every
    /// record. Returns the targets released.
    pub fn account_changed(&mut self) -> Vec<Target> {
        let targets: Vec<Target> = self.held.keys().cloned().collect();
        targets
            .into_iter()
            .filter(|target| self.end(target))
            .collect()
    }

    /// A terminal event for the record at `target`. An attempt that may have
    /// left is retired: its own decoded answer still settles it, and an end
    /// lost or unsent releases it at once. Otherwise the record is released.
    /// Returns whether it was.
    fn end(&mut self, target: &Target) -> bool {
        match self.held.get_mut(target) {
            Some(record) if record.state == State::Out => {
                record.retired = true;
                false
            }
            Some(_) => self.held.remove(target).is_some(),
            None => false,
        }
    }

    /// The lost record a review reaching `target` shows, with the record's
    /// own computers, path and point and none of its earlier results. A
    /// copy whose source path a withdrawal mark covers is never shown:
    /// [`Self::observe`] releases it.
    pub fn lost(&self, target: &Target, marks: &Marks) -> Option<&Record> {
        let record = self
            .held
            .get(target)
            .filter(|record| record.state == State::Lost)?;
        match &record.new.write {
            Write::Bring { pair, .. }
                if marks.covers(&record.new.source, &pair.project_id, &pair.from.path) =>
            {
                None
            }
            _ => Some(record),
        }
    }
}

#[cfg(test)]
mod tests;
