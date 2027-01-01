//! One review of several updates, judged package by package.
//!
//! The review is checked by the very rules that check a single update's
//! ([`super::judge`]), and what they hold against it is then laid at the
//! packages it is about: a package chosen here answers for itself and for
//! every package only it, or it among others, brings in. What can't be laid
//! at one of them holds the whole review.
//!
//! On top of what holds a single update, a package that needs the person to
//! choose something, or to connect or install something new, is held:
//! those are decided in its own review. So is one whose review doesn't say
//! what happens to its access, which its own review would show as a report
//! to read.

use std::collections::{BTreeMap, HashSet};

use super::super::{plugin::PluginAccess, present, words};
use super::{
    Access, Answered, Assessment, Binding, Blocker, Chosen, FLOW, FleetChange, Line, Operation,
    PLUGIN, checked_uses, judge, push, root,
};
use crate::wire::projects::review::body::Changelog;
use crate::wire::projects::review::{AccessRow, Growth, PackageRef, Review, ReviewedChange};

/// What a package that has something to pick from says when it is left out.
pub const NEEDS_CHOICE: &str = "Needs your choice";

/// What one chosen package of the review comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The review confirms that its access stays as it is and that no saved
    /// data gets lost.
    Unchanged,
    /// Its access changes, in ways the review says completely.
    Asks,
    /// It can't be approved together with others, for this reason.
    Out(String),
}

/// A review of several updates, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Together {
    pub assessment: Assessment,
    /// What holds the review and is about none of its packages in
    /// particular. While there is any, no part of it can be relied on.
    pub whole: Vec<Blocker>,
    /// Each chosen package's verdict, in the order chosen.
    pub verdicts: Vec<(String, Verdict)>,
    /// The packages the review moves or adds beside the chosen ones, each
    /// with the chosen ones that bring it in.
    brought: Vec<(String, Vec<String>)>,
    notes: BTreeMap<String, Changelog>,
    growth: BTreeMap<String, Vec<Growth>>,
}

impl Together {
    /// Whether the review holds exactly the chosen packages and nothing in
    /// it keeps any of them back.
    pub fn stands(&self) -> bool {
        self.whole.is_empty()
            && self.assessment.blockers.is_empty()
            && !self
                .verdicts
                .iter()
                .any(|(_, verdict)| matches!(verdict, Verdict::Out(_)))
    }

    pub fn verdict(&self, package: &str) -> Option<&Verdict> {
        self.verdicts
            .iter()
            .find(|(name, _)| name == package)
            .map(|(_, verdict)| verdict)
    }

    /// The version the review moves `package` from.
    pub fn moved_from(&self, package: &str) -> Option<&str> {
        match self.assessment.line(package)?.change.as_ref()? {
            FleetChange::Updated { from } => Some(from),
            _ => None,
        }
    }

    /// The packages the review adds or moves because of `package`.
    pub fn brought(&self, package: &str) -> impl Iterator<Item = &Line> {
        self.brought
            .iter()
            .filter(move |(_, by)| by.iter().any(|one| one == package))
            .filter_map(|(name, _)| self.assessment.line(name))
    }

    pub fn notes(&self, package: &str) -> Option<&Changelog> {
        self.notes.get(package)
    }

    pub fn growth(&self, package: &str) -> &[Growth] {
        self.growth.get(package).map_or(&[], Vec::as_slice)
    }
}

/// `review`, which `answered` brought to the opening `opening` over
/// `route`, checked as the update of exactly `chosen`. A package named in
/// `barred` may not come in with another: the person was shown that it
/// isn't part of this update.
pub fn assess_together(
    route: &str,
    opening: u64,
    answered: &Answered,
    chosen: &[PackageRef],
    barred: &[&str],
    review: &Review,
) -> Together {
    let mut whole = Vec::new();
    binding(route, opening, answered, chosen, review, &mut whole);
    let targets: Vec<Chosen<'_>> = chosen
        .iter()
        .map(|one| Chosen {
            package: &one.package,
            version: &one.version,
        })
        .collect();
    let assessment = judge(Operation::Update, &targets, review, whole.clone(), true);
    let mut held = Holds {
        targets: &targets,
        assessment: &assessment,
        reasons: vec![None; targets.len()],
        whole,
    };
    held.incomplete(review);
    for (at, one) in targets.iter().enumerate() {
        let mut own = Vec::new();
        let subject = targets.len() == 1 || one.package == review.subject.name;
        root(Operation::Update, *one, subject, review, &mut own);
        if let Some(blocker) = own.first() {
            held.hold(at, blocker.words().into());
        }
    }
    held.blockers(review);
    if review
        .update
        .as_ref()
        .is_some_and(|update| !checked_uses(update))
    {
        held.all(Blocker::AccessUnchecked(review.subject.name.clone()));
    }
    let mut asks = vec![false; targets.len()];
    let mut brought = Vec::new();
    for line in &assessment.packages {
        let own = targets.iter().any(|one| one.package == line.name);
        if !own && line.change == Some(FleetChange::AlreadyInstalled) {
            continue;
        }
        let by = held.brought_by(&line.name);
        if by.is_empty() {
            held.all(Blocker::Ambiguous(line.name.clone()));
            continue;
        }
        let found = if !own && barred.contains(&line.name.as_str()) {
            Verdict::Out(super::NOT_CHECKED.into())
        } else {
            changes(&assessment, line, own)
        };
        for &at in &by {
            match &found {
                Verdict::Unchanged => {}
                Verdict::Asks => asks[at] = true,
                Verdict::Out(reason) => held.hold(at, reason.clone()),
            }
        }
        if !own {
            let by = by.iter().map(|&at| targets[at].package.to_owned());
            brought.push((line.name.clone(), by.collect()));
        }
    }
    for pick in review.picks.iter().flat_map(|picks| &picks.sections) {
        for one in &pick.packages {
            for at in held.brought_by(&one.package) {
                held.hold(at, NEEDS_CHOICE.into());
            }
        }
    }
    let Holds { reasons, whole, .. } = held;
    let verdicts = targets
        .iter()
        .zip(reasons)
        .zip(asks)
        .map(|((one, reason), asks)| {
            let verdict = match reason {
                Some(reason) => Verdict::Out(reason),
                None if asks => Verdict::Asks,
                None => Verdict::Unchanged,
            };
            (one.package.to_owned(), verdict)
        })
        .collect();
    Together {
        assessment,
        whole,
        verdicts,
        brought,
        notes: review
            .packages
            .iter()
            .filter_map(|row| Some((row.name.clone(), row.changelog.clone()?)))
            .collect(),
        growth: super::flows(review)
            .filter_map(|(fact, flow)| {
                let proof = flow.update.as_ref()?.access.as_ref()?;
                proof
                    .wider
                    .then(|| (fact.package.clone(), proof.growth.clone()))
            })
            .collect(),
    }
}

/// Whether the answer is this opening's: its connection, its opening, and
/// an update of exactly the chosen packages at the chosen versions.
fn binding(
    route: &str,
    opening: u64,
    answered: &Answered,
    chosen: &[PackageRef],
    review: &Review,
    whole: &mut Vec<Blocker>,
) {
    let mut wrong = |binding| push(whole, Blocker::NotThisOpening(binding));
    if answered.route != route {
        wrong(Binding::Receiver);
    }
    if answered.opening != opening {
        wrong(Binding::Opening);
    }
    let one;
    let named: &[PackageRef] = match &review.change {
        ReviewedChange::Updates(list) => list,
        ReviewedChange::Update { name, version } => {
            one = [PackageRef {
                package: name.clone(),
                version: version.clone(),
            }];
            &one
        }
        ReviewedChange::Add { .. } | ReviewedChange::ApproveHere { .. } => {
            return wrong(Binding::Operation);
        }
    };
    let distinct: HashSet<&str> = named.iter().map(|one| one.package.as_str()).collect();
    if named.len() != chosen.len()
        || distinct.len() != named.len()
        || !named.iter().all(|one| chosen.contains(one))
    {
        wrong(Binding::Package);
    }
    if !chosen
        .iter()
        .any(|one| one.package == review.subject.name && one.version == review.subject.version)
    {
        wrong(Binding::Version);
    }
}

/// What the review holds against each chosen package, the first reason
/// found, and against all of them together.
struct Holds<'a> {
    targets: &'a [Chosen<'a>],
    assessment: &'a Assessment,
    reasons: Vec<Option<String>>,
    whole: Vec<Blocker>,
}

impl Holds<'_> {
    fn hold(&mut self, at: usize, reason: String) {
        self.reasons[at].get_or_insert(reason);
    }

    fn all(&mut self, blocker: Blocker) {
        push(&mut self.whole, blocker);
    }

    /// The chosen packages, by their place, that bring `package` in: itself
    /// when it is one, else each that is reached through the packages the
    /// review says bring it. Empty when the review doesn't say.
    fn brought_by(&self, package: &str) -> Vec<usize> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut next = vec![package];
        while let Some(name) = next.pop() {
            if !seen.insert(name) {
                continue;
            }
            if let Some(at) = self.targets.iter().position(|one| one.package == name) {
                found.push(at);
            } else if let Some(line) = self.assessment.line(name) {
                next.extend(line.parents.iter().map(String::as_str));
            }
        }
        found.sort_unstable();
        found
    }

    /// Lays `reason` at every chosen package that brings `package` in;
    /// false when none is known to.
    fn lay(&mut self, package: &str, reason: &str) -> bool {
        let by = self.brought_by(package);
        for &at in &by {
            self.hold(at, reason.to_owned());
        }
        !by.is_empty()
    }

    /// The packages the service says it couldn't check, each with the line
    /// its own review has for it. Said first, as it says more than the
    /// checks that fail because of it.
    fn incomplete(&mut self, review: &Review) {
        if review.complete {
            return;
        }
        let mut laid = !review.incomplete.is_empty();
        for entry in &review.incomplete {
            let line = words::unchecked(std::slice::from_ref(entry), Some(&review.subject));
            laid &= self.lay(&entry.package, &line.join(" "));
        }
        if !laid {
            self.all(Blocker::Incomplete);
        }
    }

    fn blockers(&mut self, review: &Review) {
        let assessment = self.assessment;
        for blocker in &assessment.blockers {
            let package = match blocker {
                // The answer's own binding is held already, and each chosen
                // package's row is checked on its own.
                Blocker::NotThisOpening(_) | Blocker::Incomplete => continue,
                Blocker::Proposal | Blocker::MalformedSection(_) => None,
                Blocker::Choice(key) => review
                    .picks
                    .iter()
                    .flat_map(|picks| &picks.sections)
                    .find(|pick| pick.key == *key)
                    .and_then(|pick| pick.packages.first())
                    .map(|one| one.package.as_str()),
                Blocker::Script { source_ref, .. } | Blocker::TooLarge(source_ref) => review
                    .sources
                    .iter()
                    .find(|source| source.source_ref == *source_ref)
                    .map(|source| source.package.as_str())
                    .or_else(|| {
                        super::flows(review)
                            .find(|(_, flow)| flow.source.source_ref == *source_ref)
                            .map(|(fact, _)| fact.package.as_str())
                    }),
                Blocker::UnknownKind { package, .. }
                | Blocker::UnknownStatus { package, .. }
                | Blocker::UnrecognizedFact { package, .. }
                | Blocker::Uncovered { package, .. }
                | Blocker::Unlisted { package, .. }
                | Blocker::Connections(package)
                | Blocker::Ambiguous(package)
                | Blocker::Versions(package)
                | Blocker::AccessUnchecked(package)
                | Blocker::ClearsValues(package)
                | Blocker::WiderAccess(package)
                | Blocker::Archives(package) => Some(package.as_str()),
            };
            if !package.is_some_and(|package| self.lay(package, blocker.words())) {
                self.all(blocker.clone());
            }
        }
    }
}

/// What the change does to the access of the one package `line` lists.
/// `own` is whether the package was chosen, and not brought in by another.
fn changes(assessment: &Assessment, line: &Line, own: bool) -> Verdict {
    let unchecked = || Verdict::Out(super::ACCESS_UNCHECKED.into());
    let exact = |package: &str, version: &str| package == line.name && version == line.version;
    match &line.change {
        Some(FleetChange::Updated { .. }) => {
            // An update names the two archives of every package it moves.
            if !assessment
                .comparable
                .iter()
                .any(|pair| pair.package == line.name && pair.to.version == line.version)
            {
                return Verdict::Out(super::MISMATCH.into());
            }
        }
        Some(change @ (FleetChange::Added | FleetChange::Removed)) if !own => {
            // A package with an access of its own that the person doesn't
            // have yet, or one that goes, is decided in its own review.
            let plain = *change == FleetChange::Added && has_no_access(&line.kind);
            return if plain {
                Verdict::Unchanged
            } else {
                Verdict::Out(format!(
                    "{} {} {}",
                    present::change_words(change),
                    line.name,
                    line.version
                ))
            };
        }
        // The other checks hold a chosen package that isn't updated.
        _ => return unchecked(),
    }
    match line.kind.as_str() {
        FLOW => match assessment
            .cards()
            .find(|card| exact(&card.package, &card.version))
            .and_then(|card| card.access.as_ref())
        {
            Some(Access::NoChange) => Verdict::Unchanged,
            // Only flows whose entire growth could be described have an
            // entry here. Data loss is held independently by the assessment.
            Some(Access::Wider(_))
                if assessment.new_access.iter().any(|a| a.package == line.name) =>
            {
                Verdict::Asks
            }
            _ => unchecked(),
        },
        PLUGIN => {
            let Some(card) = assessment
                .plugins()
                .find(|card| exact(&card.package, &card.version))
            else {
                return unchecked();
            };
            match &card.access {
                Some(PluginAccess::Kept) => Verdict::Unchanged,
                Some(PluginAccess::Changes(moves)) => {
                    if !moves.is_empty() {
                        return Verdict::Out(present::NEW_CONNECTION.into());
                    }
                    let mut grows = card
                        .update
                        .as_ref()
                        .and_then(|u| u.added_scopes.as_ref())
                        .is_some_and(|scopes| !scopes.is_empty());
                    let rows = card.update.iter().flat_map(|update| &update.rows);
                    for row in rows {
                        match row {
                            AccessRow::AddedConnector { .. } => {
                                return Verdict::Out(present::NEW_CONNECTION.into());
                            }
                            AccessRow::AddedSignIn { .. } | AccessRow::ChangedSignIn { .. } => {
                                return Verdict::Out(present::NEW_SIGN_IN.into());
                            }
                            AccessRow::AddedAction { .. } | AccessRow::ChangedAction { .. } => {
                                grows = true
                            }
                            _ => {}
                        }
                    }
                    if grows {
                        Verdict::Asks
                    } else {
                        Verdict::Unchanged
                    }
                }
                Some(PluginAccess::Unchecked) | None => unchecked(),
            }
        }
        kind if has_no_access(kind) => Verdict::Unchanged,
        // An ability's report says in prose what it can do, and nothing
        // compares it with what the installed version could.
        _ => unchecked(),
    }
}

/// The kinds that can do nothing by themselves: what a persona can do comes
/// from the flows and plugins it brings, which are listed on their own.
fn has_no_access(kind: &str) -> bool {
    matches!(kind, "skill" | "persona" | "memory-profile")
}
