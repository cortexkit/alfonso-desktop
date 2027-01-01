//! What a review shows, checked against itself and against the opening it
//! answers.
//!
//! Only a package's fleet row says what the change does to it: its status
//! and, for an update, the version it moves from. A module's facts carry
//! their own status and an update's own revision number; those are the
//! module's view on its computer and are never compared with the fleet
//! row. A fact belongs to a package by its exact name and version, and to
//! nothing else.
//!
//! A review can be approved only when it accounts for everything it
//! changes. Every package it adds or updates is covered at that version by
//! some module's section: by a flow's facts only when the package is a
//! flow, and by a plain report only when the report has visible text. Each
//! script a flow names is declared once in `sources[]`, for the same
//! package and version, with the same digest, length and language, and
//! with digests on both sides in the form the service writes them. Every
//! declared script is named by a flow. No section covers a package the
//! review doesn't list. Anything missing,
//! repeated, contradicting itself or of a shape no recorded review shows
//! is a [`Blocker`]: the review stays readable, and approving it is never
//! offered.

use std::collections::{HashMap, HashSet};

use super::picks;
mod growth;
pub(super) use growth::TEMPLATE_CHANGED;
mod together;
use super::plugin::{self, PluginAccess, PluginCard};
use super::{
    ACCESS_UNCHECKED, Answered, MISMATCH, NEEDS_CARD, NOT_CHECKED, Opening, Operation, PROPOSAL,
    SCRIPT_MAX, TOO_LARGE,
};
use crate::wire::persona_authoring::github_skill;
use crate::wire::projects::catalog_uses::{Detach, UserKind};
use crate::wire::projects::review::{
    Archive, Fact, FactBody, Flow, Need, Package, PackageRef, PackageStatus, Pick, Review,
    ReviewUse, ReviewedChange, SectionBody, Source, SourceRef, Update,
};
pub use together::{Together, Verdict, assess_together};

/// The package kinds the recorded reviews show, which the app can show in
/// full.
pub(super) const RECORDED_KINDS: [&str; 6] = [
    "ability",
    "flow",
    "memory-profile",
    "persona",
    "plugin",
    "skill",
];

/// Which part of an opening an answer doesn't match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// Another connection answered than the one the opening asked.
    Receiver,
    /// It answers another opening.
    Opening,
    /// It reviews another change: an add for an update or the other way
    /// round, or the package isn't added or updated as chosen.
    Operation,
    /// It reviews another package.
    Package,
    /// It reviews another version.
    Version,
}

/// What a script's declaration and the flows that name it disagree on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptFault {
    /// No `sources[]` entry declares the script a flow names.
    Undeclared,
    /// More than one `sources[]` entry declares it.
    DeclaredTwice,
    /// Its declaration names another package, version, digest, length or
    /// language than the flow that names it.
    Disagrees,
    /// More than one flow names it.
    Shared,
    /// No flow names it.
    Unused,
    /// Its digest, as a flow names it or as `sources[]` declares it, isn't
    /// a SHA-256 digest in the form the service writes ([`is_sha256`]). Two
    /// such values agreeing proves nothing.
    Digest,
}

/// Why a review can't be approved. Each one holds approval whatever else
/// the review says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// The answer isn't for this opening.
    NotThisOpening(Binding),
    /// Agent Coordination (the module that hires Alfonsos) prepared the
    /// review for a proposal to hire one. It is approved with the hire, on
    /// the proposal's card, never applied here as an install.
    Proposal,
    /// The service says not every module answered for the packages.
    Incomplete,
    /// A package of a kind no recorded review shows.
    UnknownKind {
        package: String,
        kind: String,
    },
    /// A fleet status word no recorded review shows.
    UnknownStatus {
        package: String,
        status: String,
    },
    /// A module's fact of a kind no recorded review shows, or a flow or a
    /// plugin with further facts whose shape none shows.
    UnrecognizedFact {
        package: String,
        version: String,
    },
    /// A list to pick from, by its key, that the app can't offer: of a kind
    /// no recording shows, for a package the change doesn't add or update
    /// at that version, named twice, or with options or counts that can't
    /// be picked from as it says. Only an approval card can make such a
    /// choice for now.
    Choice(String),
    /// The sign-ins a package needs, as its module names them, aren't the
    /// ones the review lists for it, or the review lists one twice.
    Connections(String),
    /// The package the review is of isn't in it exactly once, or is listed
    /// as another kind than the review's subject, or a package is listed
    /// twice, or a module describes a package as a flow when its fleet row
    /// says it is another kind.
    Ambiguous(String),
    /// A package whose versions contradict its status: updated with no
    /// version it moves from, or from the version it moves to, or naming a
    /// version it moves from when it doesn't move.
    Versions(String),
    /// A package added or updated that no section covers at its version.
    Uncovered {
        package: String,
        version: String,
    },
    /// A section covering a package at a version the review doesn't list.
    Unlisted {
        package: String,
        version: String,
    },
    /// A section with nothing in it (no facts, or a report with no visible
    /// text or no packages), a module's section given twice, or two flows
    /// for one package version.
    MalformedSection(String),
    /// A script the flows and `sources[]` don't agree on.
    Script {
        source_ref: SourceRef,
        fault: ScriptFault,
    },
    /// A script declared larger than the app reads ([`SCRIPT_MAX`]).
    TooLarge(SourceRef),
    /// An update of this package whose access-change facts are missing, cut
    /// short, or of a shape no recorded review shows.
    AccessUnchecked(String),
    ClearsValues(String),
    /// A flow of this package gets more access, and the app can't say all of
    /// it. What it can say is the person's to allow
    /// ([`Assessment::new_access`]).
    WiderAccess(String),
    /// A pair of archives the update claims for this package that doesn't
    /// match the package's own row, names a package twice or for another
    /// update, or names an archive by a value that isn't a SHA-256 digest in
    /// the form the service writes ([`is_sha256`]).
    Archives(String),
}

impl Blocker {
    /// What the review says for this reason.
    pub fn words(&self) -> &'static str {
        match self {
            Self::Proposal => PROPOSAL,
            Self::Choice(_) => NEEDS_CARD,
            Self::AccessUnchecked(_) => ACCESS_UNCHECKED,
            Self::ClearsValues(_) => {
                "Update is unavailable because an automation would erase saved data."
            }
            Self::WiderAccess(_) => {
                "Update is unavailable because an automation needs access that Alfonso can\u{2019}t describe."
            }
            Self::TooLarge(_) => TOO_LARGE,
            Self::Script { .. } | Self::Archives(_) => MISMATCH,
            _ => NOT_CHECKED,
        }
    }
}

/// What the change does to one package for the whole fleet, from its
/// status alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FleetChange {
    Added,
    /// Moves from the version named.
    Updated {
        from: String,
    },
    Removed,
    /// Already installed at this version; the change keeps it.
    AlreadyInstalled,
}

impl FleetChange {
    pub fn words(&self) -> String {
        match self {
            Self::Added => "Added".into(),
            Self::Updated { from } => format!("Updated from {from}"),
            Self::Removed => "Removed".into(),
            Self::AlreadyInstalled => "Already installed".into(),
        }
    }
}

/// Who published one package, from that package's own row. A dependency
/// never takes its parent's publisher, nor its parent's certification as
/// CortexKit's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The publisher's scope, with its `@`, or the repository of a skill
    /// that comes from GitHub.
    pub scope: String,
    /// The service certifies this exact package as CortexKit's own.
    pub first_party: bool,
}

/// One package of the review, as its fleet row says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: String,
    pub name: String,
    pub version: String,
    /// None when the status is a word the app doesn't know or contradicts
    /// the row's versions; such a review can't be approved.
    pub change: Option<FleetChange>,
    pub origin: Origin,
    /// The packages that bring this one in.
    pub parents: Vec<String>,
    pub summary: String,
    /// Skill names in archive path order. The review reader already checked
    /// each name against its exact file path.
    pub bundled_skills: Vec<String>,
}

/// A package from a publisher other than CortexKit, which the review names
/// with [`NOT_OURS`](super::NOT_OURS): its publisher's scope and its exact
/// name and version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outside {
    pub scope: String,
    pub package: String,
    pub version: String,
}

/// A script as the review declares it and one flow names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub source_ref: SourceRef,
    pub package: String,
    pub version: String,
    pub sha256: String,
    pub bytes: u64,
    pub language: String,
}

/// What an update changes in what a flow can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    /// More access, a line for each thing.
    Wider(Vec<AccessLine>),
    /// Permissions may narrow. Losing saved data is checked separately.
    NoChange,
    /// It couldn't be checked; never shown as no change.
    Unchecked,
}

/// One flow, as its module describes it for the review. It carries no
/// script text: a script is read only when its disclosure is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowCard {
    pub package: String,
    pub version: String,
    /// From the package's own fleet row; none when the review doesn't list
    /// the package at this version.
    pub origin: Option<Origin>,
    /// From the package's own fleet row, never from the module's fact.
    pub change: Option<FleetChange>,
    pub title: String,
    pub purpose: String,
    pub explanation: String,
    pub runs: String,
    pub can_read: Vec<String>,
    pub can_change: Vec<String>,
    /// Additional disclosures stay in the order served. Several settings
    /// can have the same label without being the same fact.
    pub details: Vec<super::present::Fact>,
    pub warnings: Vec<String>,
    /// The flow's script, when the review declares it as the flow names
    /// it; its Source code disclosure opens only then.
    pub script: Option<Declared>,
    /// Only for a package the change updates, or a flow whose module
    /// reports a change in access.
    pub access: Option<Access>,
}

/// One module's part of the review, in the review's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// A module's typed facts: one card per flow.
    Flows {
        module_id: String,
        label: String,
        cards: Vec<FlowCard>,
    },
    /// A module's typed facts: one card per plugin.
    Plugins {
        module_id: String,
        label: String,
        plugins: Vec<PluginCard>,
    },
    /// The plain report of a module that sends no typed facts, kept whole,
    /// with the packages it covers.
    Report {
        module_id: String,
        label: String,
        text: String,
        packages: Vec<PackageRef>,
    },
}

/// Two archives the review claims an update moves one package between,
/// which can be compared file by file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub package: String,
    pub from: Archive,
    pub to: Archive,
}

/// More access that a flow gets with its new version, which its module names
/// completely and the app can say in full.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAccess {
    pub package: String,
    pub title: String,
    pub lines: Vec<AccessLine>,
}

/// One thing a flow may do that it couldn't before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessLine {
    pub words: String,
    /// The operation's exact name, where `words` are its service's own
    /// description, which can say less than the operation does.
    pub exact: Option<String>,
}

/// A review, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    /// Every package, in the review's order.
    pub packages: Vec<Line>,
    pub parts: Vec<Part>,
    /// The packages not published by CortexKit, each by its own row.
    pub outside: Vec<Outside>,
    /// For an update, how many things use the package, counted in full.
    pub used_by_total: Option<u64>,
    /// The archive pairs a comparison can be asked for.
    pub comparable: Vec<Pair>,
    /// The lists the person picks from before approving, in the review's
    /// order; none when the review offers none, or offers one the app
    /// can't.
    pub picks: Vec<Pick>,
    /// The sign-ins the packages need, in the review's order.
    pub connections: Vec<Need>,
    /// What flows may do that their installed versions couldn't, each for the
    /// person to allow by a tick of its own before approving.
    pub new_access: Vec<NewAccess>,
    /// Why the review can't be approved; empty when it can.
    pub blockers: Vec<Blocker>,
}

impl Assessment {
    /// Whether nothing in the review holds its approval.
    pub fn approvable(&self) -> bool {
        self.blockers.is_empty()
    }

    /// Every flow card, in the review's order.
    pub fn cards(&self) -> impl Iterator<Item = &FlowCard> {
        self.parts.iter().flat_map(|part| match part {
            Part::Flows { cards, .. } => cards.as_slice(),
            Part::Plugins { .. } | Part::Report { .. } => &[],
        })
    }

    /// Every plugin card, in the review's order.
    pub fn plugins(&self) -> impl Iterator<Item = &PluginCard> {
        self.parts.iter().flat_map(|part| match part {
            Part::Plugins { plugins, .. } => plugins.as_slice(),
            Part::Flows { .. } | Part::Report { .. } => &[],
        })
    }

    /// The fleet row of `name`.
    pub fn line(&self, name: &str) -> Option<&Line> {
        self.packages.iter().find(|line| line.name == name)
    }
}

pub(super) fn push(blockers: &mut Vec<Blocker>, blocker: Blocker) {
    if !blockers.contains(&blocker) {
        blockers.push(blocker);
    }
}

/// The kind of package a flow fact can describe.
const FLOW: &str = "flow";
const PLUGIN: &str = "plugin";

/// Whether `text` is a SHA-256 digest in the form the service writes one:
/// 64 lowercase hexadecimal characters, as every digest in the recorded
/// reviews, script ranges and comparisons is. Anything else names no
/// content, so two copies of it that agree prove nothing.
pub(super) fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether a module's plain report has anything a reader can see: some
/// character that is neither whitespace nor drawn as nothing (control and
/// format characters, zero-width spaces and the like). A report without one
/// tells the person nothing, so it can't account for a package.
pub(super) fn visible(text: &str) -> bool {
    text.chars()
        .any(|ch| !ch.is_whitespace() && !crate::code_text::is_invisible(ch))
}

/// One package a review was asked for, at the version chosen.
#[derive(Clone, Copy, Debug)]
struct Chosen<'a> {
    package: &'a str,
    version: &'a str,
}

/// `review`, which `answered` brought to `opening`, checked.
pub fn assess(opening: &Opening, answered: &Answered, review: &Review) -> Assessment {
    let mut blockers = Vec::new();
    binding(opening, answered, review, &mut blockers);
    let chosen = Chosen {
        package: &opening.package,
        version: &opening.version,
    };
    judge(opening.operation, &[chosen], review, blockers, false)
}

/// `review`, checked as one of `operation` on every package of `chosen`,
/// with what `blockers` already holds against it. A review of one package
/// and one of several are checked here alike.
fn judge(
    operation: Operation,
    chosen: &[Chosen<'_>],
    review: &Review,
    mut blockers: Vec<Blocker>,
    together: bool,
) -> Assessment {
    if review.requested_by.is_some() {
        push(&mut blockers, Blocker::Proposal);
    }
    if !review.complete {
        push(&mut blockers, Blocker::Incomplete);
    }
    let packages = lines(review, &mut blockers);
    for one in chosen {
        let subject = chosen.len() == 1 || one.package == review.subject.name;
        root(operation, *one, subject, review, &mut blockers);
    }
    let owned = owned(review, &mut blockers);
    let mut connections = picks::connections(review, &packages, &mut blockers);
    let mut parts = parts(
        review,
        &packages,
        &owned,
        &connections,
        &mut blockers,
        together,
    );
    // The Connect button is independent of Install. A conflicting sign-in
    // cannot be offered even when approval itself is already blocked.
    connections.retain(|need| {
        !blockers.iter().any(
            |reason| matches!(reason, Blocker::Connections(package) if package == &need.package),
        )
    });
    coverage(review, &mut blockers);
    let (comparable, used_by_total) = update(operation, chosen, review, &mut parts, &mut blockers);
    for part in &mut parts {
        let Part::Flows {
            module_id, cards, ..
        } = part
        else {
            continue;
        };
        for card in cards {
            if !matches!(card.change, Some(FleetChange::Updated { .. })) {
                continue;
            }
            if module_id != "basal" {
                push(
                    &mut blockers,
                    Blocker::AccessUnchecked(card.package.clone()),
                );
                card.access = Some(Access::Unchecked);
            }
            if !comparable.iter().any(|pair| pair.package == card.package) {
                push(&mut blockers, Blocker::Archives(card.package.clone()));
                card.access = Some(Access::Unchecked);
            }
        }
    }
    // Only the install and update reviews present these permissions. A
    // local approval has a different summary and cannot stand in for one.
    for part in &parts {
        let Part::Plugins {
            module_id, plugins, ..
        } = part
        else {
            continue;
        };
        for plugin in plugins {
            let scoped = plugin
                .connector
                .as_ref()
                .is_some_and(|c| c.scopes.is_some())
                || plugin
                    .update
                    .as_ref()
                    .is_some_and(|u| u.added_scopes.is_some());
            if scoped
                && (module_id != "plexus"
                    || operation == Operation::ApproveHere
                    || (matches!(plugin.change, Some(FleetChange::Updated { .. }))
                        && !comparable.iter().any(|pair| pair.package == plugin.package)))
            {
                push(
                    &mut blockers,
                    Blocker::AccessUnchecked(plugin.package.clone()),
                );
            }
        }
    }
    let picks = picks::picks(review, &packages, &parts, &mut blockers);
    let outside = review
        .packages
        .iter()
        .map(|package| (package, origin(package)))
        // A skill on GitHub that only leaves asks nobody to trust it.
        .filter(|(package, origin)| {
            !origin.first_party
                && (package.publisher.is_some() || package.status != PackageStatus::Removed)
        })
        .map(|(package, origin)| Outside {
            scope: origin.scope,
            package: package.name.clone(),
            version: package.version.clone(),
        })
        .collect();
    let new_access = parts
        .iter()
        .filter_map(|part| match part {
            Part::Flows { cards, .. } => Some(cards),
            Part::Plugins { .. } | Part::Report { .. } => None,
        })
        .flatten()
        .filter(|card| !blockers.contains(&Blocker::WiderAccess(card.package.clone())))
        .filter_map(|card| match &card.access {
            Some(Access::Wider(lines)) => Some(NewAccess {
                package: card.package.clone(),
                title: card.title.clone(),
                lines: lines.clone(),
            }),
            _ => None,
        })
        .collect();
    Assessment {
        packages,
        parts,
        outside,
        used_by_total,
        comparable,
        picks,
        connections,
        new_access,
        blockers,
    }
}

/// Whether the answer is this opening's: its connection, its opening, and
/// the change, package and version it chose.
fn binding(opening: &Opening, answered: &Answered, review: &Review, blockers: &mut Vec<Blocker>) {
    let mut wrong = |binding| push(blockers, Blocker::NotThisOpening(binding));
    if answered.route != opening.route {
        wrong(Binding::Receiver);
    }
    if answered.opening != opening.id {
        wrong(Binding::Opening);
    }
    let (operation, name, version) = match &review.change {
        ReviewedChange::Add { name, version } => (Operation::Add, name, version.as_deref()),
        ReviewedChange::Update { name, version } => {
            (Operation::Update, name, Some(version.as_str()))
        }
        // A review of several updates is never one package's own, even when
        // that package is among them.
        ReviewedChange::Updates(_) => return wrong(Binding::Operation),
        ReviewedChange::ApproveHere { .. } if opening.operation != Operation::ApproveHere => {
            return wrong(Binding::Operation);
        }
        ReviewedChange::ApproveHere { name, version } => {
            (Operation::ApproveHere, name, Some(version.as_str()))
        }
    };
    if operation != opening.operation {
        wrong(Binding::Operation);
    }
    if *name != opening.package || review.subject.name != opening.package {
        wrong(Binding::Package);
    }
    if version != Some(opening.version.as_str()) || review.subject.version != opening.version {
        wrong(Binding::Version);
    }
}

/// Where a package comes from. The reader takes no row without a publisher
/// unless its name spells a skill on GitHub.
fn origin(package: &Package) -> Origin {
    match &package.publisher {
        Some(publisher) => Origin {
            scope: publisher.scope.clone(),
            first_party: publisher.first_party(),
        },
        None => Origin {
            scope: github_skill(&package.name)
                .map_or_else(|| "GitHub".into(), |(repository, _)| on_github(repository)),
            first_party: false,
        },
    }
}

/// What stands for a publisher where a skill comes from a repository.
pub(super) fn on_github(repository: &str) -> String {
    format!("{repository} on GitHub")
}

/// Each package's fleet row, with what holds approval in it.
fn lines(review: &Review, blockers: &mut Vec<Blocker>) -> Vec<Line> {
    let mut seen = HashSet::new();
    let mut lines = Vec::with_capacity(review.packages.len());
    for package in &review.packages {
        if !seen.insert(package.name.as_str()) {
            push(blockers, Blocker::Ambiguous(package.name.clone()));
        }
        let kind = package.kind.as_str();
        if !RECORDED_KINDS.contains(&kind) {
            push(
                blockers,
                Blocker::UnknownKind {
                    package: package.name.clone(),
                    kind: package.kind.clone(),
                },
            );
        }
        let change = match fleet_change(package) {
            Ok(change) => Some(change),
            Err(blocker) => {
                push(blockers, blocker);
                None
            }
        };
        lines.push(Line {
            kind: package.kind.clone(),
            name: package.name.clone(),
            version: package.version.clone(),
            change,
            origin: origin(package),
            parents: package.parents.clone(),
            summary: package.summary.clone(),
            bundled_skills: package
                .bundled_skills
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|skill| skill.name.clone())
                .collect(),
        });
    }
    lines
}

/// What the change does to `package`, by its status and the version it
/// moves from, which only an update names.
fn fleet_change(package: &Package) -> Result<FleetChange, Blocker> {
    match (&package.status, &package.from_version) {
        (PackageStatus::Unrecognized(status), _) => Err(Blocker::UnknownStatus {
            package: package.name.clone(),
            status: status.clone(),
        }),
        (PackageStatus::Added, None) => Ok(FleetChange::Added),
        (PackageStatus::Updated, Some(from)) if *from != package.version => {
            Ok(FleetChange::Updated { from: from.clone() })
        }
        (PackageStatus::Removed, None) => Ok(FleetChange::Removed),
        (PackageStatus::Present, None) => Ok(FleetChange::AlreadyInstalled),
        _ => Err(Blocker::Versions(package.name.clone())),
    }
}

/// Whether a package the review is of is listed once, at the chosen
/// version, and added or updated as chosen; and as the subject's kind, when
/// it is the `subject`: a review of several names only its first as that.
fn root(
    operation: Operation,
    chosen: Chosen<'_>,
    subject: bool,
    review: &Review,
    blockers: &mut Vec<Blocker>,
) {
    let rows: Vec<&Package> = review
        .packages
        .iter()
        .filter(|package| package.name == chosen.package)
        .collect();
    let [row] = rows.as_slice() else {
        push(blockers, Blocker::Ambiguous(chosen.package.to_owned()));
        return;
    };
    if subject && row.kind != review.subject.kind {
        push(blockers, Blocker::Ambiguous(chosen.package.to_owned()));
    }
    if row.version != chosen.version {
        push(blockers, Blocker::NotThisOpening(Binding::Version));
    }
    let status = match operation {
        Operation::Add => PackageStatus::Added,
        Operation::Update => PackageStatus::Updated,
        Operation::ApproveHere => PackageStatus::Present,
    };
    if row.status != status {
        push(blockers, Blocker::NotThisOpening(Binding::Operation));
    }
}

/// Every flow of the review with its fact.
fn flows(review: &Review) -> impl Iterator<Item = (&Fact, &Flow)> {
    review
        .sections
        .iter()
        .filter_map(|section| match &section.body {
            SectionBody::Facts(facts) => Some(facts),
            SectionBody::Text { .. } => None,
        })
        .flatten()
        .filter_map(|fact| match &fact.body {
            FactBody::Flow(flow) => Some((fact, &**flow)),
            FactBody::Connector(_) | FactBody::Unrecognized(_) => None,
        })
}

/// The scripts a flow owns: each named by exactly one flow and declared
/// exactly once, for that flow's package and version, with the digest,
/// length and language the flow names, a digest in the service's form on
/// both sides, and within the app's limit. Every other script, and every
/// declared script no flow names, holds approval.
fn owned(review: &Review, blockers: &mut Vec<Blocker>) -> HashMap<SourceRef, Declared> {
    let mut named: HashMap<&SourceRef, usize> = HashMap::new();
    for (_, flow) in flows(review) {
        *named.entry(&flow.source.source_ref).or_default() += 1;
    }
    let mut fault = |source_ref: &SourceRef, fault| {
        push(
            blockers,
            Blocker::Script {
                source_ref: source_ref.clone(),
                fault,
            },
        );
    };
    let mut owned = HashMap::new();
    for (fact, flow) in flows(review) {
        let named_as = &flow.source;
        let source_ref = &named_as.source_ref;
        let declarations: Vec<&Source> = review
            .sources
            .iter()
            .filter(|declared| declared.source_ref == *source_ref)
            .collect();
        let declared = match declarations.as_slice() {
            [] => {
                fault(source_ref, ScriptFault::Undeclared);
                continue;
            }
            [one] => *one,
            _ => {
                fault(source_ref, ScriptFault::DeclaredTwice);
                continue;
            }
        };
        if named[source_ref] > 1 {
            fault(source_ref, ScriptFault::Shared);
            continue;
        }
        if !is_sha256(&named_as.sha256) || !is_sha256(&declared.sha256) {
            fault(source_ref, ScriptFault::Digest);
            continue;
        }
        let agrees = declared.package == fact.package
            && declared.version == fact.version
            && declared.sha256 == named_as.sha256
            && declared.bytes == named_as.bytes
            && declared.language == named_as.language;
        if !agrees {
            fault(source_ref, ScriptFault::Disagrees);
            continue;
        }
        owned.insert(
            source_ref.clone(),
            Declared {
                source_ref: source_ref.clone(),
                package: declared.package.clone(),
                version: declared.version.clone(),
                sha256: declared.sha256.clone(),
                bytes: declared.bytes,
                language: declared.language.clone(),
            },
        );
    }
    let mut seen = HashSet::new();
    for declared in &review.sources {
        if !seen.insert(&declared.source_ref) {
            fault(&declared.source_ref, ScriptFault::DeclaredTwice);
        }
        if !named.contains_key(&declared.source_ref) {
            fault(&declared.source_ref, ScriptFault::Unused);
        }
        if !is_sha256(&declared.sha256) {
            fault(&declared.source_ref, ScriptFault::Digest);
        }
    }
    // Checked apart from the rest, so an oversize script is never reserved
    // or read whatever else is wrong with it.
    for declared in &review.sources {
        if declared.bytes > SCRIPT_MAX {
            owned.remove(&declared.source_ref);
            push(blockers, Blocker::TooLarge(declared.source_ref.clone()));
        }
    }
    owned
}

/// The review's sections as parts, with what holds approval in them.
/// `needs` is every sign-in the review lists.
fn parts(
    review: &Review,
    lines: &[Line],
    owned: &HashMap<SourceRef, Declared>,
    needs: &[Need],
    blockers: &mut Vec<Blocker>,
    together: bool,
) -> Vec<Part> {
    let listed: HashMap<(&str, &str), &Line> = lines
        .iter()
        .map(|line| ((line.name.as_str(), line.version.as_str()), line))
        .collect();
    let mut modules = HashSet::new();
    let mut carded = HashSet::new();
    let mut parts = Vec::with_capacity(review.sections.len());
    for section in &review.sections {
        let malformed = || Blocker::MalformedSection(section.module_id.clone());
        if !modules.insert(section.module_id.as_str()) {
            push(blockers, malformed());
        }
        let unlisted = |blockers: &mut Vec<Blocker>, package: &str, version: &str| {
            if !listed.contains_key(&(package, version)) {
                push(
                    blockers,
                    Blocker::Unlisted {
                        package: package.to_owned(),
                        version: version.to_owned(),
                    },
                );
            }
        };
        let part = match &section.body {
            SectionBody::Facts(facts) => {
                if facts.is_empty() {
                    push(blockers, malformed());
                }
                let mut cards = Vec::with_capacity(facts.len());
                let mut plugins = Vec::new();
                for fact in facts {
                    unlisted(blockers, &fact.package, &fact.version);
                    let unrecognized = || Blocker::UnrecognizedFact {
                        package: fact.package.clone(),
                        version: fact.version.clone(),
                    };
                    let (FactBody::Flow(_) | FactBody::Connector(_)) = &fact.body else {
                        push(blockers, unrecognized());
                        continue;
                    };
                    if !carded.insert((fact.package.as_str(), fact.version.as_str())) {
                        push(blockers, malformed());
                    }
                    let line = listed
                        .get(&(fact.package.as_str(), fact.version.as_str()))
                        .copied();
                    match &fact.body {
                        FactBody::Flow(flow) => {
                            // A flow describes only a package whose own row
                            // says it is a flow; described as one, a skill or
                            // a persona would read as having checked what it
                            // can do.
                            if line.is_some_and(|line| line.kind != FLOW) {
                                push(blockers, Blocker::Ambiguous(fact.package.clone()));
                            }
                            cards.push(card(fact, flow, line, owned, blockers, together));
                        }
                        FactBody::Connector(connector) => {
                            // The same holds for a plugin.
                            if line.is_some_and(|line| line.kind != PLUGIN) {
                                push(blockers, Blocker::Ambiguous(fact.package.clone()));
                            }
                            plugins.push(plugin::card(fact, connector, line, needs, blockers));
                        }
                        FactBody::Unrecognized(_) => {}
                    }
                }
                // One module describes one kind of package; a section of
                // both is of a shape no recording shows.
                match (cards.is_empty(), plugins.is_empty()) {
                    (_, true) => Part::Flows {
                        module_id: section.module_id.clone(),
                        label: section.label.clone(),
                        cards,
                    },
                    (true, false) => Part::Plugins {
                        module_id: section.module_id.clone(),
                        label: section.label.clone(),
                        plugins,
                    },
                    (false, false) => {
                        push(blockers, malformed());
                        Part::Flows {
                            module_id: section.module_id.clone(),
                            label: section.label.clone(),
                            cards,
                        }
                    }
                }
            }
            SectionBody::Text { text, packages } => {
                if packages.is_empty() || !visible(text) {
                    push(
                        blockers,
                        Blocker::MalformedSection(section.module_id.clone()),
                    );
                }
                for covered in packages {
                    unlisted(blockers, &covered.package, &covered.version);
                }
                Part::Report {
                    module_id: section.module_id.clone(),
                    label: section.label.clone(),
                    text: text.clone(),
                    packages: packages.clone(),
                }
            }
        };
        parts.push(part);
    }
    parts
}

/// A flow's display comparison describes what the user will see. It does
/// not establish that the new version needs no additional permissions.
fn card(
    fact: &Fact,
    flow: &Flow,
    line: Option<&Line>,
    owned: &HashMap<SourceRef, Declared>,
    blockers: &mut Vec<Blocker>,
    together: bool,
) -> FlowCard {
    let change = line.and_then(|line| line.change.clone());
    let updated = matches!(change, Some(FleetChange::Updated { .. }));
    let mut details = Vec::new();
    for row in &flow.extra {
        if let Some(fact) = flow_detail(&row.0) {
            details.push(fact);
        } else {
            push(
                blockers,
                Blocker::UnrecognizedFact {
                    package: fact.package.clone(),
                    version: fact.version.clone(),
                },
            );
        }
    }
    let mut access = updated.then_some(Access::Unchecked);
    if let Some(update) = &flow.update {
        let mut complete = true;
        // These are display rows, not evidence that the new script has
        // the same permissions. Keep the access decision independent.
        if let Some(note) = &update.changes {
            if let Some(words) = note.0.as_str().filter(|s| visible(s)) {
                details.push(super::present::Fact {
                    label: "Author’s note",
                    words: words.into(),
                });
            } else {
                complete = false;
            }
        }
        match changes(update.rows.iter().map(|row| &row.0)) {
            Some(rows) => details.extend(rows),
            None => complete = false,
        }
        // A data reset is independent of permission growth. Neither can
        // be approved on the strength of the script summary alone.
        access = Some(Access::Unchecked);
        if let Some(proof) = &update.access {
            if proof.clears_values {
                push(blockers, Blocker::ClearsValues(fact.package.clone()));
                details.push(super::present::Fact {label:"Saved data", words:"This automation will erase its saved data the first time it runs after the update.".into()});
            }
            if proof.wider {
                let (lines, all) = growth::describe(update, together);
                if !all {
                    push(blockers, Blocker::WiderAccess(fact.package.clone()));
                }
                if updated && complete {
                    access = Some(Access::Wider(lines));
                }
            } else if updated && complete {
                access = Some(Access::NoChange);
            }
        }
    }
    if access == Some(Access::Unchecked) {
        push(blockers, Blocker::AccessUnchecked(fact.package.clone()));
    }
    FlowCard {
        package: fact.package.clone(),
        version: fact.version.clone(),
        origin: line.map(|line| line.origin.clone()),
        change,
        title: flow.title.clone(),
        purpose: flow.purpose.clone(),
        explanation: flow.explanation.clone(),
        runs: flow.runs.clone(),
        can_read: flow.can_read.clone(),
        can_change: flow.can_change.clone(),
        details,
        warnings: flow.warnings.clone(),
        script: owned.get(&flow.source.source_ref).cloned(),
        access,
    }
}

/// A new fact must be accounted for before a review can be approved. In
/// particular, do not accept a familiar label with extra decision fields.
fn flow_detail(value: &serde_json::Value) -> Option<super::present::Fact> {
    let row = value.as_object()?;
    let words = row.get("value")?.as_str()?;
    if row.len() != 2 || !visible(words) {
        return None;
    }
    let supplied = row.get("label")?.as_str()?;
    let label = ["Notifies", "Settings"]
        .into_iter()
        .find(|label| *label == supplied)?;
    Some(super::present::Fact {
        label,
        words: words.into(),
    })
}

/// What Automations says is different in the new version, in its order: the
/// lines of a flow's own description that changed, and that its script did.
/// None when a row isn't of the form it writes, so that no change goes unsaid.
fn changes<'a>(
    rows: impl Iterator<Item = &'a serde_json::Value>,
) -> Option<Vec<super::present::Fact>> {
    let mut lines = Vec::new();
    let mut script = None;
    for row in rows {
        match change(row)? {
            // The script is read separately from its verified source
            // reference, so its row carries no old text.
            ("Script", "changed", None, Some(after)) if script.is_none() => script = Some(after),
            (label, "added", None, Some(after)) => {
                lines.extend(after.lines().map(|item| format!("{label}, new: {item}")));
            }
            (label, "removed", Some(before), None) => lines.extend(
                before
                    .lines()
                    .map(|item| format!("{label}, no longer: {item}")),
            ),
            (label, "changed", Some(before), Some(after)) => {
                let one = |text: &str| text.lines().collect::<Vec<_>>().join("; ");
                lines.push(format!("{label}: {}. Before: {}", one(after), one(before)));
            }
            _ => return None,
        }
    }
    let lines = (!lines.is_empty()).then(|| super::present::Fact {
        label: "What changes",
        words: lines.join("\n"),
    });
    let script = script.map(|words| super::present::Fact {
        label: "Script",
        words: words.into(),
    });
    Some(lines.into_iter().chain(script).collect())
}

type Change<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>);

/// One row as its label, its kind of change, and the text before and after.
fn change(value: &serde_json::Value) -> Option<Change<'_>> {
    let row = value.as_object()?;
    if row.len() != 4 {
        return None;
    }
    let shown = |text: &&str| {
        visible(text)
            && !text
                .chars()
                .any(|ch| ch != '\n' && crate::code_text::is_invisible(ch))
    };
    let side = |name: &str| match row.get(name)? {
        serde_json::Value::Null => Some(None),
        text => text.as_str().filter(shown).map(Some),
    };
    Some((
        row.get("label")?.as_str().filter(shown)?,
        row.get("change")?.as_str()?,
        side("before")?,
        side("after")?,
    ))
}

/// Whether every package the change adds or updates is covered by some
/// section at its version. Typed facts must match the package kind.
/// Only reports with visible text can account for a package.
fn coverage(review: &Review, blockers: &mut Vec<Blocker>) {
    let listed: HashMap<_, _> = review
        .packages
        .iter()
        .map(|package| ((package.name.as_str(), package.version.as_str()), package))
        .collect();
    let mut covered = HashSet::new();
    for section in &review.sections {
        match &section.body {
            SectionBody::Facts(facts) => {
                covered.extend(
                    facts
                        .iter()
                        .filter_map(|fact| {
                            let kind = match fact.body {
                                FactBody::Flow(_) => FLOW,
                                FactBody::Connector(_) => PLUGIN,
                                FactBody::Unrecognized(_) => return None,
                            };
                            Some(((fact.package.as_str(), fact.version.as_str()), kind))
                        })
                        .filter(|(key, kind)| listed.get(key).is_some_and(|p| p.kind == *kind))
                        .map(|(key, _)| key),
                );
            }
            SectionBody::Text { text, packages } if visible(text) => {
                // A report may describe an updated flow but cannot supply
                // its permission comparison or saved-data decision.
                covered.extend(
                    packages
                        .iter()
                        .map(|package| (package.package.as_str(), package.version.as_str()))
                        .filter(|key| {
                            !listed.get(key).is_some_and(|p| {
                                p.kind == FLOW && p.status == PackageStatus::Updated
                            })
                        }),
                );
            }
            SectionBody::Text { .. } => {}
        }
    }
    for package in &review.packages {
        let changes = matches!(
            package.status,
            PackageStatus::Added | PackageStatus::Updated
        );
        if changes && !covered.contains(&(package.name.as_str(), package.version.as_str())) {
            push(
                blockers,
                Blocker::Uncovered {
                    package: package.name.clone(),
                    version: package.version.clone(),
                },
            );
        }
    }
}

/// The service binds the full set of uses into the review digest but shows
/// at most 256 of them. The cap applies only to names, not to access changes.
fn checked_uses(update: &Update) -> bool {
    const LIMIT: u64 = 256;
    if update.truncated != (update.used_by_total > LIMIT)
        || update.used_by.len() as u64 != update.used_by_total.min(LIMIT)
    {
        return false;
    }
    let mut seen = HashSet::new();
    update.used_by.iter().all(|item| {
        let ReviewUse::Listed {
            package,
            owner,
            detach,
            user,
        } = item
        else {
            return false;
        };
        user.kind != UserKind::Other
            && *detach != Detach::Other
            && !user.id.trim().is_empty()
            && !owner.trim().is_empty()
            && update.rows.iter().any(|row| row.package == *package)
            && seen.insert((package, owner, user.kind, &user.id))
    })
}

/// The update's archive pairs and full use count. Unknown uses never let
/// the app describe an unchecked change as keeping the same access.
fn update(
    operation: Operation,
    chosen: &[Chosen<'_>],
    review: &Review,
    parts: &mut [Part],
    blockers: &mut Vec<Blocker>,
) -> (Vec<Pair>, Option<u64>) {
    let updates = operation == Operation::Update
        || review
            .packages
            .iter()
            .any(|package| package.status == PackageStatus::Updated);
    let Some(update) = &review.update else {
        if updates {
            for one in chosen {
                push(blockers, Blocker::AccessUnchecked(one.package.to_owned()));
            }
            unchecked(parts);
        }
        return (Vec::new(), None);
    };
    // As the subject does, it names only the first of several packages.
    if !chosen.iter().any(|one| one.package == update.package) {
        push(blockers, Blocker::Archives(update.package.clone()));
    }
    if !checked_uses(update) {
        push(blockers, Blocker::AccessUnchecked(update.package.clone()));
        unchecked(parts);
    }
    let mut seen = HashSet::new();
    let mut comparable = Vec::with_capacity(update.rows.len());
    for row in &update.rows {
        let moves = review.packages.iter().any(|package| {
            package.name == row.package
                && package.status == PackageStatus::Updated
                && package.from_version.as_deref() == Some(row.from.version.as_str())
                && package.version == row.to.version
        });
        let github = github_skill(&row.package).is_some();
        let named = [&row.from, &row.to].into_iter().all(|side| {
            let (digest, other) = if github {
                (&side.content_sha256, &side.archive_sha256)
            } else {
                (&side.archive_sha256, &side.content_sha256)
            };
            other.is_none() && digest.as_deref().is_some_and(is_sha256)
        });
        if !seen.insert(row.package.as_str()) || !moves || !named {
            push(blockers, Blocker::Archives(row.package.clone()));
            continue;
        }
        // A skill on GitHub has no archives the service could compare.
        if github {
            continue;
        }
        comparable.push(Pair {
            package: row.package.clone(),
            from: row.from.clone(),
            to: row.to.clone(),
        });
    }
    // A pair counts only once it is the one pair claimed for its package.
    comparable.retain(|pair| !blockers.contains(&Blocker::Archives(pair.package.clone())));
    (comparable, Some(update.used_by_total))
}

/// Marks every flow and plugin of an updated package as one whose change
/// in access couldn't be checked.
fn unchecked(parts: &mut [Part]) {
    let updated =
        |change: &Option<FleetChange>| matches!(change, Some(FleetChange::Updated { .. }));
    for part in parts {
        match part {
            Part::Flows { cards, .. } => {
                for card in cards.iter_mut().filter(|card| updated(&card.change)) {
                    card.access = Some(Access::Unchecked);
                }
            }
            Part::Plugins { plugins, .. } => {
                for plugin in plugins.iter_mut().filter(|plugin| updated(&plugin.change)) {
                    plugin.access = Some(PluginAccess::Unchecked);
                }
            }
            Part::Report { .. } => {}
        }
    }
}
