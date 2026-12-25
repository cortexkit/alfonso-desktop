//! The local inventory establishes an offer. The checked review must then
//! prove every release the approval would cover, including dependencies.

use std::collections::{HashMap, HashSet};

use crate::wire::projects::kinds::{Installed, Local};
use crate::wire::projects::review::{FactBody, PackageRef, PackageStatus, Review, SectionBody};

use super::{Assessment, Inventory, assess::RECORDED_KINDS};

/// The minimum releases an opening must find marked in its review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Affected {
    marked: Vec<PackageRef>,
    self_only: bool,
    // Keep the exact pins and links used to establish the offer. A new pin
    // or an interrupted path must not silently replace what was opened.
    path: Vec<PathRow>,
}

impl Affected {
    pub fn marked(&self) -> &[PackageRef] {
        &self.marked
    }

    pub(super) fn within(&self, subject: &PackageRef, limit: &[PackageRef]) -> bool {
        limit.contains(subject) && self.marked.iter().all(|release| limit.contains(release))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PathRow {
    release: PackageRef,
    kind: String,
    parents: Vec<String>,
}

impl Inventory<'_> {
    /// What a fresh, complete inventory can offer for this exact pinned
    /// release. A marked release can always be offered on its own, even
    /// when the inventory can't establish its dependency graph.
    pub fn affected_approval(&self, subject: &PackageRef) -> Option<Affected> {
        Graph::read(self)?.affected(subject)
    }

    /// [`Inventory::affected_approval`] for every uniquely pinned release
    /// at once, from one reading of the graph, each with its row. While no
    /// selected release is marked nothing is offered, and the graph isn't
    /// read at all.
    pub fn affected_approvals(&self) -> Vec<(&Installed, Affected)> {
        let Some(rows) = self.current_rows() else {
            return Vec::new();
        };
        if !rows.iter().any(|row| {
            matches!(row.local, Local::Selected(_)) && row.selection.approval_here.is_some()
        }) {
            return Vec::new();
        }
        let Some(graph) = Graph::read(self) else {
            return Vec::new();
        };
        graph
            .pins
            .values()
            .filter_map(|pin| {
                let pin = (*pin)?;
                Some((pin, graph.affected(&identity(pin))?))
            })
            .collect()
    }

    pub(super) fn saved_approval_subject(
        &self,
        root: &PackageRef,
        parts: &[PackageRef],
    ) -> Option<PackageRef> {
        let graph = Graph::read(self)?;
        let mut saved = vec![root.clone()];
        for part in parts {
            if !saved.contains(part) {
                saved.push(part.clone());
            }
        }
        let eligible = |subject| {
            graph
                .affected(subject)
                .is_some_and(|affected| affected.within(subject, &saved))
        };
        if eligible(root) {
            return Some(root.clone());
        }
        let mut marked = saved[1..].iter().filter(|part| {
            graph.pin(&part.package).is_some_and(|pin| {
                pin.version == part.version && pin.selection.approval_here.is_some()
            })
        });
        let (Some(part), None) = (marked.next(), marked.next()) else {
            return None;
        };
        // A directly marked saved part can itself bring more marked releases.
        // Do not trim that new offer to fit the saved result.
        eligible(part).then(|| part.clone())
    }
}

type Edges<'a> = HashMap<&'a str, Vec<&'a str>>;

pub(super) struct Graph<'a> {
    // None in the map represents conflicting pins, not an absent package.
    pins: HashMap<&'a str, Option<&'a Installed>>,
    children: Edges<'a>,
}

impl<'a> Graph<'a> {
    pub(super) fn read(inventory: &'a Inventory<'_>) -> Option<Self> {
        let rows = inventory.current_rows()?;
        let mut pins = HashMap::new();
        let mut children = Edges::new();
        for row in rows
            .iter()
            .filter(|row| matches!(row.local, Local::Selected(_)))
        {
            pins.entry(row.name.as_str())
                .and_modify(|pin| *pin = None)
                .or_insert(Some(row));
            for parent in parents(row) {
                children.entry(parent).or_default().push(&row.name);
            }
        }
        Some(Self { pins, children })
    }

    fn pin(&self, name: &str) -> Option<&'a Installed> {
        self.pins.get(name).copied().flatten()
    }

    pub(super) fn affected(&self, subject: &PackageRef) -> Option<Affected> {
        let row = self.pin(&subject.package)?;
        if row.version != subject.version || !RECORDED_KINDS.contains(&row.kind.as_str()) {
            return None;
        }
        let Walk::Complete(reached) = walk(&subject.package, &self.children) else {
            return Self::direct(row);
        };
        let mut marked = Vec::new();
        for name in &reached {
            let Some(pin) = self.pin(name) else {
                return Self::direct(row);
            };
            if pin.selection.approval_here.is_some() {
                marked.push(*name);
            }
        }
        if marked.is_empty() {
            return None;
        }
        marked.sort_unstable();

        // Walk back from the marks to keep only releases and links that
        // establish the offer, not unrelated unmarked branches.
        let mut relevant = HashSet::new();
        let mut back = marked.clone();
        while let Some(name) = back.pop() {
            if relevant.insert(name) {
                back.extend(parents(self.pin(name)?).filter(|parent| reached.contains(parent)));
            }
        }
        let mut path: Vec<_> = relevant
            .iter()
            .filter_map(|name| self.pin(name))
            .map(|pin| path_row(pin, parents(pin).filter(|parent| relevant.contains(parent))))
            .collect();
        path.sort_unstable_by(|a, b| a.release.package.cmp(&b.release.package));
        Some(Affected {
            marked: marked
                .into_iter()
                .filter_map(|name| self.pin(name))
                .map(identity)
                .collect(),
            self_only: false,
            path,
        })
    }

    fn direct(row: &Installed) -> Option<Affected> {
        row.selection.approval_here.map(|_| Affected {
            marked: vec![identity(row)],
            self_only: true,
            path: vec![path_row(row, std::iter::empty())],
        })
    }

    /// Validate every reviewed row, then use only edges stated by the
    /// review to prove which rows belong. The inventory can veto an edge
    /// or reveal a cycle or conflicting pin, but cannot fill gaps in the
    /// review's proof.
    pub(super) fn verified_marks(
        &self,
        minimum: &Affected,
        allowed: Option<&[PackageRef]>,
        review: &Review,
        assessment: &Assessment,
    ) -> Option<Vec<PackageRef>> {
        if !assessment.approvable()
            || review.picks.is_some()
            || !review.needs.is_empty()
            || review.update.is_some()
            || (minimum.self_only && review.packages.len() != 1)
            || review.sections.iter().any(|section| {
                matches!(&section.body, SectionBody::Facts(facts) if facts.iter().any(|fact| match &fact.body {
                    FactBody::Flow(flow) => flow.update.is_some(),
                    FactBody::Connector(connector) => connector.update.is_some(),
                    FactBody::Unrecognized(_) => false,
                }))
            })
        {
            return None;
        }

        let subject = review.subject.name.as_str();
        let mut rows = HashMap::new();
        let mut marked = Vec::new();
        for row in &review.packages {
            let pin = self.pin(&row.name)?;
            let exact = identity(pin);
            if row.status != PackageStatus::Present
                || row.from_version.is_some()
                || row.kind != pin.kind
                || row.version != pin.version
                || row.approval_here != pin.selection.approval_here
                || allowed.is_some_and(|allowed| !allowed.contains(&exact))
                || rows.insert(row.name.as_str(), row).is_some()
            {
                return None;
            }
            if row.approval_here.is_some() {
                if !covered(assessment, &row.kind, &exact) {
                    return None;
                }
                marked.push(exact);
            }
        }
        if marked.is_empty()
            || !minimum
                .marked
                .iter()
                .all(|release| marked.contains(release))
        {
            return None;
        }

        let mut graph = Edges::new();
        let mut union = self.children.clone();
        for (&name, row) in &rows {
            let required_by = self.pin(name)?.selection.required_by.as_ref();
            for parent in &row.parents {
                if required_by.is_some_and(|known| !known.contains(parent)) {
                    return None;
                }
                if rows.contains_key(parent.as_str()) {
                    graph.entry(parent).or_default().push(name);
                    if required_by.is_none() {
                        union.entry(parent).or_default().push(name);
                    }
                }
            }
        }
        // An edge learned from the review can reach inventory rows it
        // doesn't list. They must still have unique pins and form no cycle.
        // A self-only opening cannot grant any of those rows.
        if !minimum.self_only
            && !matches!(walk(subject, &union), Walk::Complete(reached)
                if reached.iter().all(|name| self.pin(name).is_some()))
        {
            return None;
        }
        let Walk::Complete(reached) = walk(subject, &graph) else {
            return None;
        };
        if reached.len() != rows.len() {
            return None;
        }

        let mut useful = HashSet::from([subject]);
        let mut back: Vec<_> = marked
            .iter()
            .map(|release| release.package.as_str())
            .collect();
        while let Some(name) = back.pop() {
            if useful.insert(name) {
                back.extend(
                    rows.get(name)?
                        .parents
                        .iter()
                        .map(String::as_str)
                        .filter(|parent| rows.contains_key(parent)),
                );
            }
        }
        (useful.len() == rows.len()).then_some(marked)
    }
}

fn covered(assessment: &Assessment, kind: &str, release: &PackageRef) -> bool {
    match kind {
        "flow" => {
            let mut cards = assessment
                .cards()
                .filter(|card| card.package == release.package && card.version == release.version);
            cards.next().is_some_and(|card| card.script.is_some()) && cards.next().is_none()
        }
        "plugin" => assessment
            .plugins()
            .any(|card| card.package == release.package && card.version == release.version),
        _ => true,
    }
}

fn parents(row: &Installed) -> impl Iterator<Item = &str> {
    row.selection
        .required_by
        .iter()
        .flatten()
        .map(String::as_str)
}

fn identity(row: &Installed) -> PackageRef {
    PackageRef {
        package: row.name.clone(),
        version: row.version.clone(),
    }
}

fn path_row<'a>(pin: &Installed, parents: impl Iterator<Item = &'a str>) -> PathRow {
    let mut parents: Vec<_> = parents.map(str::to_owned).collect();
    parents.sort_unstable();
    parents.dedup();
    PathRow {
        release: identity(pin),
        kind: pin.kind.clone(),
        parents,
    }
}

enum Walk<'a> {
    Complete(HashSet<&'a str>),
    Cycle,
}

// Keep the active path distinct from completed nodes: a shared leaf is
// not a cycle, and depth need not fit the call stack.
fn walk<'a>(root: &'a str, edges: &Edges<'a>) -> Walk<'a> {
    let mut active = HashSet::new();
    let mut done = HashSet::new();
    let mut stack = vec![(root, false)];
    while let Some((name, leaving)) = stack.pop() {
        if leaving {
            active.remove(name);
            done.insert(name);
        } else if !done.contains(name) {
            if !active.insert(name) {
                return Walk::Cycle;
            }
            stack.push((name, true));
            stack.extend(
                edges
                    .get(name)
                    .into_iter()
                    .flatten()
                    .map(|child| (*child, false)),
            );
        }
    }
    Walk::Complete(done)
}
