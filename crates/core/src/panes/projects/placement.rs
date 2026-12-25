//! Which computers the Projects place can name and add projects to, the one
//! label each computer goes by, which computer holds a head row's Alfonso,
//! and how many computers hold a folder of a project.
//!
//! This computer's machine id comes only from the directory
//! (`project.computers`). A paired computer is known by the box id its
//! pairing records; its transport fingerprint is only the key into its link
//! and offers. Neither a name, a folder path nor the directory's order ever
//! identifies a computer.

use std::collections::{BTreeMap, HashSet};

use crate::model::Place;
use crate::wire::places::PairedComputer;
pub use crate::wire::projects::computers::Candidate;
use crate::wire::projects::computers::{Locations, is_machine_id};
use crate::wire::projects::{Listing, Project};

/// This computer and the paired computers the place can name.
pub struct Computers<'a> {
    /// `None` until a directory read names this computer: an older
    /// Entorhinal's reply, or no read, leaves every paired computer out.
    this_computer: Option<&'a str>,
    candidates: Vec<Candidate<'a>>,
    /// Some paired entry has no box id, shares one, or names this computer.
    unidentified: bool,
}

impl<'a> Computers<'a> {
    /// `this_computer` is the last id a directory read on this connection
    /// gave for this computer. `paired` is every entry of the account's
    /// paired inventory, before any link, offer or readiness filter: a box
    /// id two entries share names neither, whether or not either is online,
    /// and a link two entries share, or a blank one, reaches neither.
    pub fn new(
        this_computer: Option<&'a str>,
        paired: impl IntoIterator<Item = PairedComputer<'a>>,
    ) -> Self {
        let this_computer = this_computer.filter(|id| is_machine_id(id));
        let paired: Vec<_> = paired.into_iter().collect();
        let shared_box = |machine: &str| {
            paired
                .iter()
                .filter(|other| other.box_id == Some(machine))
                .count()
                > 1
        };
        let shared_link = |fingerprint: &str| {
            paired
                .iter()
                .filter(|other| other.fingerprint == fingerprint)
                .count()
                > 1
        };
        let mut candidates = Vec::new();
        let mut unidentified = false;
        for entry in &paired {
            match entry.box_id {
                Some(machine)
                    if is_machine_id(machine)
                        && this_computer.is_some_and(|here| here != machine)
                        && !shared_box(machine)
                        && !entry.fingerprint.trim().is_empty()
                        && !shared_link(entry.fingerprint) =>
                {
                    candidates.push(Candidate {
                        machine,
                        fingerprint: entry.fingerprint,
                    });
                }
                _ => unidentified = true,
            }
        }
        Self {
            this_computer,
            candidates,
            unidentified,
        }
    }

    pub fn this_computer(&self) -> Option<&'a str> {
        self.this_computer
    }

    /// In the inventory's order, which says nothing about a computer.
    pub fn candidates(&self) -> &[Candidate<'a>] {
        &self.candidates
    }

    pub fn candidate(&self, machine: &str) -> Option<Candidate<'a>> {
        self.candidates
            .iter()
            .copied()
            .find(|candidate| candidate.machine == machine)
    }

    /// How many computers hold a folder of `project`, or `None` when the
    /// sources can't say for every computer. `directory` is the current
    /// directory read, `None` while it is out of date. `listing` gives each
    /// computer's current project listing by machine id, this computer's
    /// included, and `None` for one not read since it last changed.
    ///
    /// A computer's listing decides for it. Without one, a paired computer
    /// counts only where the directory lists it for the project with a
    /// folder (a shared key, or one without): a computer missing there may
    /// not have published its folders yet, and a row with neither says
    /// nothing.
    pub fn folder_count<'l>(
        &self,
        project: &str,
        directory: Option<&Locations>,
        listing: impl Fn(&str) -> Option<&'l Listing>,
    ) -> Option<usize> {
        let here = self.this_computer?;
        let directory = directory?;
        if directory.this_computer.as_deref() != Some(here)
            || directory.skipped != 0
            || self.unidentified
        {
            return None;
        }
        let mut listed = HashSet::new();
        let mut with_folder = HashSet::new();
        for row in directory.projects.get(project).into_iter().flatten() {
            let machine = row.computer.machine.as_str();
            // A computer listed twice for one project contradicts itself,
            // and one the place can't name might hold a folder or not.
            if !listed.insert(machine) || (machine != here && self.candidate(machine).is_none()) {
                return None;
            }
            if row.unkeyed || row.root_keys.iter().any(|key| !key.trim().is_empty()) {
                with_folder.insert(machine);
            }
        }
        let mut count = 0;
        let paired = self.candidates.iter().map(|candidate| candidate.machine);
        for machine in std::iter::once(here).chain(paired) {
            let holds = match listing(machine) {
                Some(list) => holds(list, project)?,
                None if machine != here && with_folder.contains(machine) => true,
                None => return None,
            };
            count += usize::from(holds);
        }
        Some(count)
    }
}

/// Whether a listing shows a folder of `project`, or `None` when it can't
/// tell or contradicts itself: no project list, a row with no id, which
/// could be any project, the project listed twice, or the project's row
/// unreadable as a folder fact.
fn holds(listing: &Listing, project: &str) -> Option<bool> {
    let mut found = None;
    for row in listing.projects.as_ref()? {
        match row.id() {
            None => return None,
            Some(id) if id == project => {
                if found.replace(row).is_some() {
                    return None;
                }
            }
            Some(_) => {}
        }
    }
    found.map_or(Some(false), has_folder)
}

/// Whether the project's row says it has a folder here. `None` for a row
/// with nothing about its folders, an empty path, root records that name
/// a folder its roots leave out or disagree on whether there is one, or a
/// project made without a folder that lists one.
fn has_folder(project: &Project) -> Option<bool> {
    let roots = project.roots.as_deref();
    let records = project.root_records.as_deref();
    let mut paths = roots.into_iter().flatten().map(String::as_str).chain(
        records
            .into_iter()
            .flatten()
            .map(|record| record.root.as_str()),
    );
    if paths.any(|path| path.trim().is_empty()) {
        return None;
    }
    if let (Some(roots), Some(records)) = (roots, records)
        && (roots.is_empty() != records.is_empty()
            || records.iter().any(|record| !roots.contains(&record.root)))
    {
        return None;
    }
    let has = match (roots, records) {
        (Some(roots), _) => !roots.is_empty(),
        (None, Some(records)) => !records.is_empty(),
        (None, None) => return None,
    };
    if project.without_folder() {
        return (!has).then_some(false);
    }
    Some(has)
}

/// The card's words for a folder count. Only more than one computer is
/// worth saying.
pub fn computers_on_card(count: Option<usize>) -> Option<String> {
    count
        .filter(|&count| count > 1)
        .map(|count| format!("{count} computers"))
}

/// The words after the workspace in a project's detail, as for the card.
pub fn computers_in_detail(count: Option<usize>) -> Option<String> {
    count
        .filter(|&count| count > 1)
        .map(|count| format!("Folders on {count} computers"))
}

/// This computer's label, with the name its Computers inventory gives it.
pub fn this_computer_label(name: Option<&str>) -> String {
    match trimmed(name) {
        Some(name) => format!("{name} · This computer"),
        None => "This computer".into(),
    }
}

/// The one label each computer goes by, wherever the place names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    this_computer: Option<String>,
    here: String,
    /// Each candidate's label, by its machine id.
    peers: BTreeMap<String, String>,
}

impl Labels {
    /// `here` is this computer's name in its Computers inventory.
    /// `paired_name` gives a paired computer's name there, by its
    /// fingerprint. A paired computer that has none takes the one name the
    /// current `directory` gives its machine id, if the directory's rows
    /// agree on one.
    ///
    /// Names are compared trimmed and regardless of case, across this
    /// computer and every candidate. A paired computer whose name another
    /// has, or that has none, takes the shortest start of its machine id,
    /// at least 8 digits, that no other of these computers' ids starts
    /// with. This computer never does.
    pub fn new<'n>(
        computers: &Computers<'_>,
        here: Option<&str>,
        paired_name: impl Fn(&str) -> Option<&'n str>,
        directory: Option<&Locations>,
    ) -> Self {
        let named = computers.candidates.iter().map(|&candidate| {
            let name = trimmed(paired_name(candidate.fingerprint)).or_else(|| {
                directory.and_then(|directory| directory_name(directory, candidate.machine))
            });
            (candidate.machine, name)
        });
        let peers = crate::computer_labels::peers(computers.this_computer, here, named);
        Self {
            this_computer: computers.this_computer.map(str::to_owned),
            here: this_computer_label(here),
            peers,
        }
    }

    pub fn here(&self) -> &str {
        &self.here
    }

    /// A candidate's label, by its machine id.
    pub fn peer(&self, machine: &str) -> Option<&str> {
        self.peers.get(machine).map(String::as_str)
    }

    /// An exact machine id can name either this computer or a paired one.
    /// A missing pairing is not evidence that the sender is this computer.
    pub fn machine(&self, machine: &str) -> Option<&str> {
        if self.this_computer.as_deref() == Some(machine) {
            Some(self.here())
        } else {
            self.peer(machine)
        }
    }

    /// The label of the computer that holds a head row's Alfonso, by the
    /// box id its place names, as [`crate::wire::places::holder_fingerprint`]
    /// finds a holder. `None` for a box id that is unknown, shared by two
    /// pairings or unpaired, and for a place that names no box. The
    /// project or workspace a head works in says nothing about where it is.
    pub fn head(&self, place: Option<&Place>) -> Option<&str> {
        let place = place?;
        let holder = place.holder_box.as_deref().filter(|id| is_machine_id(id))?;
        match place.status.as_str() {
            "held_here" if self.this_computer.as_deref() == Some(holder) => Some(&self.here),
            "held_elsewhere" => self.peer(holder),
            _ => None,
        }
    }
}

fn trimmed(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

/// The one name the directory's project and workspace rows give `machine`;
/// none where they give it different names.
pub fn directory_name<'d>(directory: &'d Locations, machine: &str) -> Option<&'d str> {
    let projects = directory
        .projects
        .values()
        .flatten()
        .map(|row| &row.computer);
    let mut names = projects
        .chain(directory.workspaces.values().flatten())
        .filter(|computer| computer.machine == machine)
        .filter_map(|computer| trimmed(computer.name.as_deref()));
    let first = names.next()?;
    names.all(|name| name == first).then_some(first)
}

/// A new project's id for the computer whose current listing is `chosen`.
/// It is none of the ids `chosen`, this computer's listing (`here`) or the
/// last directory read name, so a project this computer or the directory
/// knows is never registered again under its id on another computer. Only
/// `chosen` must have been read: until it is there is no id.
pub fn new_project_id_on(
    chosen: &Listing,
    here: Option<&Listing>,
    directory: Option<&Locations>,
    name: &str,
    fallback: &str,
) -> Option<String> {
    chosen.projects.as_ref()?;
    let projects = chosen
        .projects
        .iter()
        .chain(here.and_then(|here| here.projects.as_ref()))
        .flatten()
        .filter_map(Project::id);
    let listed = directory
        .into_iter()
        .flat_map(|directory| directory.projects.keys().map(String::as_str));
    Some(super::fresh_id(
        "pj",
        name,
        fallback,
        projects.chain(listed),
    ))
}

/// A new workspace's id for the computer whose current listing is
/// `chosen`, as [`new_project_id_on`] picks a project's.
pub fn new_workspace_id_on(
    chosen: &Listing,
    here: Option<&Listing>,
    directory: Option<&Locations>,
    name: &str,
    fallback: &str,
) -> Option<String> {
    chosen.workspaces.as_ref()?;
    let workspaces = chosen
        .workspaces
        .iter()
        .chain(here.and_then(|here| here.workspaces.as_ref()))
        .flatten()
        .filter_map(|workspace| workspace.workspace_id.as_deref());
    let listed = directory
        .into_iter()
        .flat_map(|directory| directory.workspaces.keys().map(String::as_str));
    Some(super::fresh_id(
        "wk",
        name,
        fallback,
        workspaces.chain(listed),
    ))
}

#[cfg(test)]
mod tests;
