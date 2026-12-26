//! The approvals sent while the app runs, each under its own request key,
//! and how each one stands.
//!
//! A press that approves a review sends exactly one apply, under a key that
//! belongs to that one approval ([`Tuple`]): the computer, the change, the
//! package and version, the review and its digest, and the choices made in
//! it. A key is never sent for anything else, and nothing is ever sent
//! again on the app's own. Closing the dialog cancels nothing.
//!
//! While an approval's ending is unknown (its answer is out, was lost, or
//! the service says it is still being saved), it is the one unresolved
//! approval of its package on its computer: every opening of that package
//! on that computer shows its status, and no new review is prepared and no
//! new key made until it has ended. Its status is read only by its own key,
//! never by the review's id, and only at the person's press of Check status.
//!
//! The service saying that it was saved or refused ends it. So does the
//! service having no record of its key, once it is asked over a newer
//! connection than the approval's own or after it started again: what the
//! approval went out to is gone then, so it never arrived. Should it get
//! through after all, the next review finds the package installed, or is
//! refused as changed. Asked over the approval's own connection, no record
//! says nothing yet: the request may still be on its way.

use std::borrow::Cow;
use std::collections::HashMap;

use super::inventory::Inventory;
use super::words::Noun;
use super::{ApprovalStage, Ending, Operation, Reviewed, Together};
use crate::gate;
use crate::wire::Op;
use crate::wire::card_picks;
use crate::wire::projects::Request;
use crate::wire::projects::review::{
    self as wire, Applied, Code, PackageRef, Refusal, Reply, ReviewDigest, ReviewId, Status,
};

/// A cursor on the current service, tied to an uninterrupted watch. A later
/// watch may report the same incarnation; it does not prove continuity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceContinuity {
    pub incarnation: String,
    pub watch: u64,
}

/// Provenance of a local connection, never inferred from its route or name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptOrigin {
    pub connection: u64,
    pub epoch: u64,
    pub service: Option<ServiceContinuity>,
    pub computer: Option<String>,
}

impl AttemptOrigin {
    pub fn uninterrupted_with(&self, current: &Self) -> bool {
        self.connection == current.connection
            && self.epoch == current.epoch
            && self.service.is_some()
            && self.service == current.service
            && !self.proven_different(current)
    }

    pub fn same_computer(&self, current: &Self) -> bool {
        match (&self.computer, &current.computer) {
            (Some(original), Some(current)) => original == current,
            _ => self.uninterrupted_with(current),
        }
    }

    fn proven_different(&self, current: &Self) -> bool {
        matches!((&self.computer, &current.computer), (Some(a), Some(b)) if a != b)
    }

    /// Whether `later`, seen after this, is a newer connection to the same
    /// computer, or its service after a newer start: whatever was still out
    /// over this one can't arrive any more.
    fn is_over_by(&self, later: &Self) -> bool {
        let started_again = matches!((&self.service, &later.service),
            (Some(then), Some(now)) if then.incarnation != now.incarnation);
        !self.proven_different(later)
            && (self.connection != later.connection || self.epoch != later.epoch || started_again)
    }
}

/// A fleet review holds the package on a route, regardless of the version
/// being installed or updated. A local approval holds just one release on
/// one computer; the local route string is the same on every computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewKey {
    Fleet {
        route: String,
        package: String,
    },
    ApproveHere {
        route: String,
        subject: PackageRef,
        origin: AttemptOrigin,
    },
}

impl ReviewKey {
    pub fn fleet(route: &str, package: &str) -> Self {
        Self::Fleet {
            route: route.into(),
            package: package.into(),
        }
    }

    /// Proof of a match is not structural equality: a later connection
    /// can match by computer id, but an unknown id needs continuity.
    pub fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::ApproveHere {
                    route,
                    subject,
                    origin,
                },
                Self::ApproveHere {
                    route: other_route,
                    subject: other_subject,
                    origin: other_origin,
                },
            ) => {
                route == other_route
                    && subject == other_subject
                    && origin.same_computer(other_origin)
            }
            (Self::Fleet { .. }, Self::Fleet { .. }) => self == other,
            (Self::Fleet { .. }, Self::ApproveHere { .. })
            | (Self::ApproveHere { .. }, Self::Fleet { .. }) => false,
        }
    }

    fn holds(&self, attempt: &Attempt) -> bool {
        let tuple = &attempt.tuple;
        match self {
            Self::Fleet { route, package } => attempt.is_fleet_at(route, package),
            Self::ApproveHere {
                route,
                subject,
                origin,
            } => {
                tuple.operation == Operation::ApproveHere
                    && tuple.route == *route
                    && tuple.package == subject.package
                    && tuple.version == subject.version
                    && attempt.is_on(Some(origin))
            }
        }
    }
}

/// What the person picked in the lists an approval's review offers, list
/// by list, or none for a review that offers no lists. Part of what a press
/// approves, so a change to them can never slip past a press.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selections(Option<card_picks::Selections>);

impl Selections {
    /// No lists: what the approval of a review that offers none carries.
    pub fn none() -> Self {
        Self(None)
    }

    /// Every list of the review, with what was picked in each.
    pub fn picked(picked: card_picks::Selections) -> Self {
        Self(Some(picked))
    }

    /// What the apply sends; none for a review that offers no lists.
    pub fn sent(&self) -> Option<&card_picks::Selections> {
        self.0.as_ref()
    }

    /// The picks as the input gate's operation names them: each list's key
    /// and how many were picked in it, then each id, every part after its
    /// length; nothing for a review that offers no lists.
    fn framed(&self) -> String {
        self.0
            .iter()
            .flatten()
            .fold(String::new(), |mut all, (key, ids)| {
                let count = ids.len().to_string();
                let mut parts: Vec<&str> = vec![key, &count];
                parts.extend(ids.iter().map(String::as_str));
                all.push_str(&framed(&parts));
                all
            })
    }
}

/// Exactly what one press approves, and the key it goes out under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tuple {
    /// The connection to the computer that prepared the review, as the app
    /// names it.
    pub route: String,
    pub operation: Operation,
    pub package: String,
    pub version: String,
    pub review_id: ReviewId,
    pub review_digest: ReviewDigest,
    pub selections: Selections,
    pub request_key: String,
}

impl Tuple {
    /// The operation the press must authorize at the input gate: this
    /// approval and no other. Each part is written with its length, so no
    /// two different approvals read the same.
    pub fn operation(&self) -> gate::Operation {
        let change = match self.operation {
            Operation::Add => "add",
            Operation::Update => "update",
            Operation::ApproveHere => "approve_here",
        };
        let mut choice = framed(&[
            &self.request_key,
            self.review_id.as_str(),
            self.review_digest.as_str(),
        ]);
        choice.push_str(&self.selections.framed());
        gate::Operation {
            kind: Op::CatalogReviewApply.name(),
            target: framed(&[&self.route, change, &self.package, &self.version]),
            choice,
        }
    }

    /// The apply this approval sends, with exactly its selections.
    pub fn request(&self) -> Request {
        wire::apply(
            &self.review_id,
            &self.review_digest,
            &self.request_key,
            self.selections.sent(),
        )
    }
}

/// `parts` one after another, each after its length in bytes.
fn framed(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| format!("{}:{part}", part.len()))
        .collect()
}

/// A local review lost the connection or service identity it was opened on.
/// Only a write that never reached the transport can release its reservation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalInterruption {
    BeforeHandoff,
    AfterHandoff,
    Status,
}

/// How one approval stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The apply is out.
    Sent,
    /// The service says an apply of this review is still being saved, so
    /// this one is not known to have ended. Its status can be checked.
    Applying,
    /// The apply's answer was lost, couldn't be read, or the status read
    /// didn't say how it ended. Its status can be checked.
    Lost,
    /// The status read is out.
    Checking,
    /// The fleet's selection was saved, at this generation of the fleet's
    /// install. Not proof that any computer has the packages ready.
    Applied { generation: u64 },
    /// The service refused the apply, with its detail; nothing was saved.
    Refused(Refusal),
    /// The status read says the apply was refused, for this reason.
    StatusRefused(Code),
    /// The service has no record of the apply although what it went out over
    /// is gone: it never arrived, and nothing was saved.
    NeverArrived,
    /// The service says the key belongs to another request: nothing about
    /// this approval can be learned from it, and nothing is read by it.
    Conflict,
    /// The apply never left this computer, as the connection proves. A fleet
    /// write can use its key on a new press; a local approval needs a new review.
    NotSent,
}

impl State {
    /// Whether the approval may still be saved or refused: no new review of
    /// its package on its computer can start until it has ended.
    pub fn unresolved(&self) -> bool {
        matches!(
            self,
            Self::Sent | Self::Applying | Self::Lost | Self::Checking
        )
    }
}

/// One package that an approval of several updates moves, with the name the
/// person read beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub package: String,
    pub name: String,
    pub from: String,
    pub to: String,
}

/// One approval sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// What it approves. An approval of several updates has the first of
    /// them here and all of them in `moved`.
    pub tuple: Tuple,
    /// Every package an approval of several updates moves, in the review's
    /// order; empty for an approval of one package.
    pub moved: Vec<Moved>,
    /// The other packages the review brought, each by its exact name and
    /// version: the parts each computer reports readiness of apart from the
    /// package itself.
    pub parts: Vec<PackageRef>,
    /// The exact marked releases, in verified review order. Unmarked rows
    /// are needed for receipt readiness, not for approval or exclusion.
    pub marked: Vec<PackageRef>,
    /// The original saved result's identities, if it opened this approval.
    pub saved_limit: Option<Vec<PackageRef>>,
    pub origin: Option<AttemptOrigin>,
    pub computer_name: Option<String>,
    /// The kind of package the approved review was of, as the dialog names
    /// it, so every opening that shows this approval names it the same.
    pub noun: Noun,
    pub state: State,
    reserved: Vec<String>,
    receipt_revision: Option<u64>,
    /// The connection and service the status read that is out, or was last
    /// answered, was asked of.
    asked_of: Option<AttemptOrigin>,
    /// When it was sent among the session's approvals.
    order: u64,
}

impl Attempt {
    pub fn subject(&self) -> PackageRef {
        PackageRef {
            package: self.tuple.package.clone(),
            version: self.tuple.version.clone(),
        }
    }

    /// Compare to current proof; uncertainty is not evidence of a match.
    pub fn is_on(&self, current: Option<&AttemptOrigin>) -> bool {
        self.origin
            .as_ref()
            .zip(current)
            .is_some_and(|(original, current)| original.same_computer(current))
    }

    fn is_fleet_at(&self, route: &str, package: &str) -> bool {
        self.tuple.operation.is_fleet()
            && self.tuple.route == route
            && if self.moved.is_empty() {
                self.tuple.package == package
            } else {
                self.moved.iter().any(|one| one.package == package)
            }
    }

    /// The operation the press must authorize at the input gate. For
    /// several updates it names every package with both its versions, so no
    /// press for one list can approve another.
    pub fn operation(&self) -> gate::Operation {
        let mut operation = self.tuple.operation();
        if !self.moved.is_empty() {
            let mut parts = vec![self.tuple.route.as_str(), "updates"];
            for one in &self.moved {
                parts.extend([&*one.package, &*one.from, &*one.to]);
            }
            operation.target = framed(&parts);
        }
        operation
    }

    /// This approval as one of `package` alone, for a place that shows that
    /// package: an approval of several updates reads there as the update of
    /// that one. Any other approval is itself.
    pub fn of_package(&self, package: &str) -> Cow<'_, Self> {
        let Some(one) = self.moved.iter().find(|one| one.package == package) else {
            return Cow::Borrowed(self);
        };
        let mut alone = self.clone();
        alone.tuple.package = one.package.clone();
        alone.tuple.version = one.to.clone();
        alone.moved = Vec::new();
        alone.parts = Vec::new();
        Cow::Owned(alone)
    }

    pub fn is_saved(&self) -> bool {
        matches!(self.state, State::Applied { .. })
    }

    /// A final refusal can contradict the installed list even if the person
    /// closed the dialog before the answer arrived. A failed status *read*
    /// leaves the attempt unresolved and says nothing about the list.
    pub fn refusal_invalidates_inventory(&self) -> bool {
        if self.tuple.operation != Operation::ApproveHere {
            return false;
        }
        let code = match &self.state {
            State::Refused(refusal) => refusal.code(),
            State::StatusRefused(code) => code.clone(),
            _ => return false,
        };
        Ending::approval_refusal(&code, ApprovalStage::AfterPress, false).refresh_inventory()
    }

    /// The exact saved root and parts; never consult a newer result for
    /// the package when opening or recovering a local approval from here.
    pub fn releases(&self) -> Vec<PackageRef> {
        let mut releases = vec![self.subject()];
        for part in &self.parts {
            if !releases.contains(part) {
                releases.push(part.clone());
            }
        }
        releases
    }

    pub fn approval_subject(&self, inventory: &Inventory<'_>) -> Option<PackageRef> {
        if !self.tuple.operation.is_fleet() || !self.is_saved() {
            return None;
        }
        inventory.saved_approval_subject(&self.subject(), &self.parts)
    }

    /// Never report receipt readiness from a pre-apply list or another computer.
    pub fn receipt_inventory_is_current(
        &self,
        current: Option<&AttemptOrigin>,
        revision: u64,
    ) -> bool {
        self.tuple.operation == Operation::ApproveHere
            && self.is_saved()
            && self.is_on(current)
            && self.receipt_revision.is_some_and(|saved| revision > saved)
    }

    pub fn receipt_computer(&self, current: Option<&AttemptOrigin>) -> &str {
        self.computer_name
            .as_deref()
            .unwrap_or(if self.is_on(current) {
                super::words::THIS_COMPUTER
            } else {
                "another computer"
            })
    }

    pub(super) fn submitting(
        tuple: Tuple,
        reviewed: &Reviewed,
        noun: Noun,
        origin: Option<AttemptOrigin>,
        computer_name: Option<String>,
        saved_limit: Option<Vec<PackageRef>>,
    ) -> Self {
        let packages = &reviewed.review().packages;
        let parts = packages
            .iter()
            .filter(|row| row.name != reviewed.opening().package)
            .filter(|row| {
                matches!(
                    row.status,
                    wire::PackageStatus::Added
                        | wire::PackageStatus::Updated
                        | wire::PackageStatus::Present
                )
            })
            .map(|row| PackageRef {
                package: row.name.clone(),
                version: row.version.clone(),
            })
            .collect();
        let marked = reviewed.marked().to_vec();
        let reserved = if reviewed.opening().operation.is_fleet() {
            packages.iter().map(|row| row.name.clone()).collect()
        } else {
            marked
                .iter()
                .map(|release| release.package.clone())
                .collect()
        };
        Self {
            tuple,
            moved: Vec::new(),
            parts,
            marked,
            saved_limit,
            origin,
            computer_name,
            noun,
            reserved,
            state: State::Sent,
            receipt_revision: None,
            asked_of: None,
            order: 0,
        }
    }

    /// The approval of `together`, the review of several updates that
    /// `tuple` names, which moves `moved`.
    pub(super) fn updating(
        tuple: Tuple,
        together: &Together,
        moved: Vec<Moved>,
        origin: Option<AttemptOrigin>,
    ) -> Self {
        let packages = &together.assessment.packages;
        let parts = packages
            .iter()
            .filter(|line| !moved.iter().any(|one| one.package == line.name))
            .map(|line| PackageRef {
                package: line.name.clone(),
                version: line.version.clone(),
            })
            .collect();
        Self {
            tuple,
            moved,
            parts,
            marked: Vec::new(),
            saved_limit: None,
            origin,
            computer_name: None,
            noun: Noun::Package,
            reserved: packages.iter().map(|line| line.name.clone()).collect(),
            state: State::Sent,
            receipt_revision: None,
            asked_of: None,
            order: 0,
        }
    }
}

/// Every approval sent this session, by its key.
#[derive(Clone, Debug, Default)]
pub struct Attempts {
    by_key: HashMap<String, Attempt>,
    sent: u64,
}

impl Attempts {
    /// The approval sent under `key`.
    pub fn get(&self, key: &str) -> Option<&Attempt> {
        self.by_key.get(key)
    }

    /// The unresolved attempt this opening may adopt, not merely an attempt
    /// that overlaps it or might have been sent to the same computer.
    pub fn unresolved(&self, key: &ReviewKey) -> Option<&Attempt> {
        self.by_key
            .values()
            .find(|attempt| attempt.state.unresolved() && key.holds(attempt))
    }

    /// The unresolved approval of several updates over `route` that moves
    /// one of `packages`.
    pub(super) fn unresolved_updates<'a>(
        &self,
        route: &str,
        mut packages: impl Iterator<Item = &'a str>,
    ) -> Option<&Attempt> {
        packages.find_map(|package| {
            self.by_key.values().find(|attempt| {
                attempt.state.unresolved()
                    && !attempt.moved.is_empty()
                    && attempt.is_fleet_at(route, package)
            })
        })
    }

    /// The newest saved result of this operation, by dispatch order.
    pub fn saved(&self, key: &ReviewKey, operation: Operation) -> Option<&Attempt> {
        self.latest_saved(|attempt| attempt.tuple.operation == operation && key.holds(attempt))
    }

    /// The sidebar combines Install and Update results, never local receipts.
    pub fn saved_fleet(&self, route: &str, package: &str) -> Option<&Attempt> {
        self.latest_saved(|attempt| attempt.is_fleet_at(route, package))
    }

    fn latest_saved(&self, matches: impl Fn(&Attempt) -> bool) -> Option<&Attempt> {
        self.by_key
            .values()
            .filter(|attempt| attempt.is_saved() && matches(attempt))
            .max_by_key(|attempt| attempt.order)
            // A result of several updates belongs to the dialog that sent
            // them. A package's own page shows no older result in its place.
            .filter(|attempt| attempt.moved.is_empty())
    }

    /// Status lines outlive the package list and always refer to the original key.
    pub fn unresolved_approvals(&self) -> impl Iterator<Item = &Attempt> {
        let mut attempts: Vec<_> = self
            .by_key
            .values()
            .filter(|attempt| {
                attempt.tuple.operation == Operation::ApproveHere && attempt.state.unresolved()
            })
            .collect();
        attempts.sort_unstable_by_key(|attempt| std::cmp::Reverse(attempt.order));
        attempts.into_iter()
    }

    /// Fill in an original id only while the link and watch that held the
    /// original press can still prove continuity.
    pub fn observe_origin(&mut self, current: &AttemptOrigin) -> bool {
        let mut learned = false;
        if let Some(computer) = &current.computer {
            for attempt in self.by_key.values_mut() {
                if let Some(original) = &mut attempt.origin
                    && original.computer.is_none()
                    && original.uninterrupted_with(current)
                {
                    original.computer = Some(computer.clone());
                    learned = true;
                }
            }
        }
        learned
    }

    /// Called only for a newly confirmed local success on the current
    /// origin. Readiness must come from a fresh read started after it.
    pub fn confirm_receipt(
        &mut self,
        key: &str,
        current: &AttemptOrigin,
        name: Option<String>,
        revision: u64,
    ) -> bool {
        let Some(attempt) = self.by_key.get_mut(key).filter(|attempt| {
            attempt.tuple.operation == Operation::ApproveHere
                && attempt.is_saved()
                && attempt.is_on(Some(current))
                && attempt.receipt_revision.is_none()
        }) else {
            return false;
        };
        attempt.computer_name = name;
        attempt.receipt_revision = Some(revision);
        true
    }

    pub(super) fn blocker(
        &self,
        tuple: &Tuple,
        origin: Option<&AttemptOrigin>,
        reserves: impl Fn(&str) -> bool,
    ) -> Option<&Attempt> {
        self.by_key
            .values()
            .filter(|attempt| {
                if !attempt.state.unresolved() {
                    return false;
                }
                if tuple.operation.is_fleet() && attempt.tuple.operation.is_fleet() {
                    return attempt.is_fleet_at(&tuple.route, &tuple.package);
                }
                // Uncertainty must exclude overlapping writes, even when it
                // is not enough to adopt or check the original attempt.
                !attempt
                    .origin
                    .as_ref()
                    .zip(origin)
                    .is_some_and(|(original, current)| original.proven_different(current))
                    && attempt.reserved.iter().any(|name| reserves(name))
            })
            .max_by_key(|attempt| (!attempt.tuple.operation.is_fleet(), attempt.order))
    }

    /// Whether an approval that hasn't ended keeps `sent` from going out:
    /// one of any package it moves, or one here of any package it touches.
    pub(super) fn blocks(&self, sent: &Attempt) -> bool {
        let taken = |package: &str| {
            self.unresolved(&ReviewKey::fleet(&sent.tuple.route, package))
                .is_some()
        };
        self.blocker(&sent.tuple, sent.origin.as_ref(), |name| {
            sent.reserved.iter().any(|held| held == name)
        })
        .is_some()
            || sent.moved.iter().any(|one| taken(&one.package))
    }

    /// Recheck exclusion before reserving this key. An unsent fleet write
    /// can go out again only for exactly the same approval. Local approval
    /// instead needs a new review, press and key even when known unsent.
    pub(super) fn bind(&mut self, mut sent: Attempt) -> bool {
        if self.blocks(&sent) {
            return false;
        }
        let order = self.sent + 1;
        if let Some(attempt) = self.by_key.get(&sent.tuple.request_key)
            && !(sent.tuple.operation.is_fleet()
                && attempt.state == State::NotSent
                && attempt.tuple == sent.tuple
                && attempt.moved == sent.moved)
        {
            return false;
        }
        sent.order = order;
        sent.state = State::Sent;
        self.by_key.insert(sent.tuple.request_key.clone(), sent);
        self.sent = order;
        true
    }

    /// The caller first matches the ticket for this particular call. A late
    /// interruption must not stop a newer status read for the same key, even
    /// though both reads put the attempt in `Checking`.
    pub fn approval_interrupted(&mut self, key: &str, when: ApprovalInterruption) -> bool {
        let Some(attempt) = self.by_key.get_mut(key) else {
            return false;
        };
        if attempt.tuple.operation != Operation::ApproveHere {
            return false;
        }
        attempt.state = match (&attempt.state, when) {
            (State::Sent, ApprovalInterruption::BeforeHandoff) => State::NotSent,
            (State::Sent | State::Applying, ApprovalInterruption::AfterHandoff)
            | (State::Checking, ApprovalInterruption::Status) => State::Lost,
            _ => return false,
        };
        true
    }

    /// Takes the answer to the apply sent under `key`; true when it changed
    /// how the approval stands. Only the apply that is out takes an answer.
    pub fn apply_answered(&mut self, key: &str, reply: Reply<Applied>) -> bool {
        let Some(attempt) = self
            .by_key
            .get_mut(key)
            .filter(|attempt| attempt.state == State::Sent)
        else {
            return false;
        };
        attempt.state = match reply {
            Reply::Read(applied) => State::Applied {
                generation: applied.generation,
            },
            Reply::Refused(refusal) => match refusal.code() {
                Code::ReviewApplying => State::Applying,
                Code::RequestKeyConflict => State::Conflict,
                _ => State::Refused(refusal),
            },
            // An answer that can't be read is not proof of anything.
            Reply::Unreadable(_) => State::Lost,
            Reply::NoAnswer(error) if crate::wire::maybe_sent(&error) => State::Lost,
            Reply::NoAnswer(_) => State::NotSent,
        };
        true
    }

    /// Check status: the read of how the approval sent under `key` ended,
    /// by that key alone. None unless its answer was lost or the service
    /// says it is still being saved, so no read is sent for an approval
    /// whose key belongs to another request, or twice at once.
    pub fn check_status(&mut self, key: &str) -> Option<(String, Request)> {
        self.check_status_on(key, None)
    }

    pub fn check_status_on(
        &mut self,
        key: &str,
        current: Option<&AttemptOrigin>,
    ) -> Option<(String, Request)> {
        let attempt = self
            .by_key
            .get_mut(key)
            .filter(|attempt| matches!(attempt.state, State::Lost | State::Applying))
            .filter(|attempt| attempt.tuple.operation.is_fleet() || attempt.is_on(current))?;
        attempt.state = State::Checking;
        attempt.asked_of = current.cloned();
        Some((attempt.tuple.route.clone(), wire::status(key)))
    }

    /// Takes the answer to the status read of `key`; true when it changed
    /// how the approval stands. Saved ends it; refused ends it with nothing
    /// saved, and so does no record of the key once what the approval went
    /// out over is gone. Anything else (no record before that, a status the
    /// app can't read, no answer) leaves it unknown, to check again. Unknown
    /// is never success.
    pub fn status_answered(&mut self, key: &str, reply: Reply<Status>) -> bool {
        let Some(attempt) = self
            .by_key
            .get_mut(key)
            .filter(|attempt| attempt.state == State::Checking)
        else {
            return false;
        };
        let gone = attempt
            .origin
            .as_ref()
            .zip(attempt.asked_of.as_ref())
            .is_some_and(|(original, asked)| original.is_over_by(asked));
        attempt.state = match reply {
            Reply::Read(Status::Unknown) if gone => State::NeverArrived,
            Reply::Read(Status::Applied { generation }) => State::Applied { generation },
            Reply::Read(Status::Refused(code)) => State::StatusRefused(code),
            Reply::Read(Status::Unknown | Status::Malformed(_))
            | Reply::Refused(_)
            | Reply::Unreadable(_)
            | Reply::NoAnswer(_) => State::Lost,
        };
        true
    }
}
