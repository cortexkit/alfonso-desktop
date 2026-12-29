//! The rules for one review of adding or updating a catalog package, as
//! Entorhinal prepares it (`catalog.review_*`, review version 2), from the
//! answer to the press that may approve it.
//!
//! A review belongs to one opening of the review dialog: the computer whose
//! connection prepared it, the change the person chose (add or update), the
//! package and version they chose it for, and that opening alone. An answer
//! that differs in any of these is never approvable here
//! ([`Blocker::NotThisOpening`]).
//!
//! What a review shows is checked against itself before it can be approved
//! ([`assess`]): each package's fleet status, its publisher, every module's
//! facts and plain reports, the scripts the facts name and, for an update,
//! the archives it moves between and what changes in access. Anything the
//! review doesn't account for, or that no recorded review shows, keeps it
//! read-only with the reason ([`Blocker`]); safety is never inferred from a
//! fact that is missing. The lists a review asks the person to pick from
//! are part of what Install approves ([`picks`]); the sign-ins its packages
//! need are not.
//!
//! Scripts and file comparisons are read only when the person opens their
//! disclosure, from the computer that prepared the review, and every range
//! is checked against what the review declared before anything of it is
//! kept ([`Reviewed::open_script`], [`Reviewed::open_comparison`]). A read
//! that got no answer can be tried again, and holds approval while its
//! disclosure is open; any other failure ends the review, which only a new
//! review recovers from. An answer to a read the review no longer waits for
//! is dropped.
//!
//! The dialog around a review ([`Opened`]) opens at once, asks for the
//! review, and sends its approval only at a press of Install, checked again
//! against what the frame drew and what the computer has installed now. Each
//! approval goes out once, under a key of its own ([`Attempts`]); while its
//! ending isn't known, it is what every opening of its package on that
//! computer shows. Once saved, each computer's own installed list says
//! whether it is ready there ([`computers`]).

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::wire::card_picks;
use crate::wire::projects::Request;
use crate::wire::projects::review::{
    self as wire, Change, Chunk, Code, Comparison, Reply, Review, ReviewDigest, ReviewId, SourceRef,
};

pub mod after_install;
mod approve_here;
mod assess;
mod attempt;
mod changes;
mod compare;
pub mod computers;
mod inventory;
mod opened;
pub mod picks;
mod plugin;
pub mod present;
pub mod rescope;
mod script;
pub mod update_all;
pub mod words;

pub use approve_here::Affected;
pub use assess::{
    Access, AccessLine, Assessment, Binding, Blocker, Declared, FleetChange, FlowCard, Line,
    NewAccess, Origin, Outside, Pair, Part, ScriptFault, Together, Verdict, assess,
    assess_together,
};
pub use attempt::{
    ApprovalInterruption, Attempt, AttemptOrigin, Attempts, Moved, ReviewKey, Selections,
    ServiceContinuity, State as AttemptState, Tuple,
};
pub use changes::{Difference, differences};
pub use compare::Compared;
pub use computers::{Computer, Ready};
pub use inventory::Inventory;
pub use opened::{
    Act, ApprovalEnding, ApprovalStage, Banner, Confirm, Drawn, Ending, Focus, Held, Leave, Notice,
    Now, Opened, Point, Press, Refocus, Sent, View, refocus,
};
pub use plugin::{PluginAccess, PluginCard};
pub use words::Noun;

/// What a package that needs a choice the app can't offer yet says. Only
/// an approval card can make such a choice for now; the review names no
/// card, so none is linked.
pub const NEEDS_CARD: &str = "This choice needs an approval card.";
/// What an update says when what it changes in access couldn't be checked.
/// Such an update is never shown as changing nothing.
pub const ACCESS_UNCHECKED: &str = "We couldn\u{2019}t check what access changes in this version.";
/// Why a flow that gets more access isn't in an update of several packages.
pub const MORE_ACCESS: &str = "Needs more access, which you allow in its own review.";
/// What a review says when a package couldn't be checked in full.
pub const NOT_CHECKED: &str = "Some packages couldn\u{2019}t be checked.";
/// What a review says when one of its parts is larger than the app reads.
pub const TOO_LARGE: &str = "The review is too large to show in full.";
/// What a review says when a script or file doesn't match what it declared.
pub const MISMATCH: &str = "These files don\u{2019}t match the review.";
/// What a review says once the service no longer holds it.
pub const EXPIRED: &str = "This review has expired.";
/// The heading of a review the service changed or replaced.
pub const CHANGED: &str = "The review changed";
/// What a review prepared for an Alfonso's hiring proposal says. When an
/// Alfonso proposes hiring another, the packages the new one needs are
/// reviewed and approved on that proposal's card, together with the hire,
/// so such a review is never applied here as an install.
pub const PROPOSAL: &str = "Review this package on the hiring proposal.";
/// What a package from a publisher other than CortexKit says, beside its
/// publisher's scope and its exact name and version.
pub const NOT_OURS: &str = "Not published by CortexKit";
/// What a script's disclosure says when its read got no answer.
pub const SOURCE_FAILED: &str = "Couldn\u{2019}t read this version\u{2019}s source code.";
/// What a comparison says when its read got no answer.
pub const COMPARE_FAILED: &str = "Couldn\u{2019}t compare these versions.";

/// The most bytes of one script the app reads: 8 MiB. A limit of this
/// app, not a claim about the service; a review declaring a larger script
/// can't be approved.
pub const SCRIPT_MAX: u64 = 8 * 1024 * 1024;

/// What a script's disclosure says while it is read: "Reading the source
/// for version 1.0.0…".
pub fn reading(version: &str) -> String {
    format!("Reading the source for version {version}\u{2026}")
}

/// The change the person chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Add,
    Update,
    ApproveHere,
}

impl Operation {
    pub fn is_fleet(self) -> bool {
        match self {
            Self::Add | Self::Update => true,
            Self::ApproveHere => false,
        }
    }
}

/// One opening of the review dialog: the change it asks a review of and
/// the connection it asks over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    /// The connection to the computer that prepares the review, as the app
    /// names it. Every read of the review goes over it.
    pub route: String,
    pub operation: Operation,
    /// The package the person chose, `@scope/name`.
    pub package: String,
    /// The exact version they chose to install, update to, or approve here.
    pub version: String,
    /// Which opening this is, among every opening the app has made.
    pub id: u64,
}

impl Opening {
    /// The request that prepares this opening's review. Preparing changes
    /// nothing and asks no one to confirm; only the approval does.
    /// `replaces` names the review a new one replaces in the same opening.
    pub fn prepare(&self, replaces: Option<&ReviewId>) -> Request {
        let (name, version) = (self.package.as_str(), self.version.as_str());
        let change = match self.operation {
            Operation::Add => Change::Add { name, version },
            Operation::Update => Change::Update { name, version },
            Operation::ApproveHere => Change::ApproveHere { name, version },
        };
        let replaces = replaces.filter(|_| self.operation != Operation::ApproveHere);
        wire::prepare(change, replaces)
    }
}

/// Where an answer came from: the connection it arrived on and the opening
/// whose request it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub route: String,
    pub opening: u64,
}

/// Names one read the review sent, so its answer is taken only while the
/// review still waits for exactly that read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(u64);

impl Ticket {
    /// A ticket no other read in this run of the app has, so an answer to
    /// an earlier review's read can never be taken for a later one's.
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// A read to send, over `route`, with the ticket its answer comes back
/// with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub ticket: Ticket,
    pub route: String,
    pub request: Request,
}

/// Why a script read or a comparison ended the whole review. Only a new
/// review recovers, even once the disclosure is closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// The service refused the read, with its code: the script or the
    /// review isn't the one shown any more (`source_unknown`,
    /// `source_mismatch`, `not_in_review`, `review_expired`,
    /// `review_replaced` and any other).
    Refused(Code),
    /// The answer was larger than the app reads.
    TooLarge,
    /// The answer wasn't a shape the service's recorded replies show, its
    /// base64 included.
    Malformed,
    /// A range of another script (its digest, length or language), or not
    /// the range asked for: at another offset, or longer or shorter than
    /// what remained, up to one read's length.
    Range,
    /// The whole script's digest isn't the one declared.
    Digest,
    /// The script isn't UTF-8 text.
    NotText,
    /// A comparison with a change the recordings don't show, sizes or
    /// digests its change contradicts, a digest not in the form the service
    /// writes, or fewer uses counted than listed.
    Comparison,
}

impl Invalid {
    /// What the review says once it has ended this way.
    pub fn words(&self) -> &'static str {
        match self {
            Self::Refused(Code::ReviewExpired) => EXPIRED,
            Self::Refused(Code::ReviewChanged | Code::ReviewReplaced | Code::ReplaceMismatch) => {
                CHANGED
            }
            Self::Refused(Code::ReviewTooLarge) | Self::TooLarge => TOO_LARGE,
            _ => MISMATCH,
        }
    }
}

/// How a disclosure stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disclosure<T> {
    Closed,
    /// Its read is out.
    Loading,
    /// Its read got no answer; Try again sends it again.
    Retry,
    /// Read and checked in full.
    Shown(T),
}

/// The approval of exactly one checked review: its id and digest, what the
/// person picked in it, from the opening and connection that read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub review_id: ReviewId,
    pub review_digest: ReviewDigest,
    /// Every list of a review that offers lists, with what was picked in
    /// it; none for a review that offers none.
    pub selections: Option<card_picks::Selections>,
    pub route: String,
    pub opening: u64,
}

impl Approval {
    /// The apply of this approval under `request_key`, the key of one
    /// press.
    pub fn request(&self, request_key: &str) -> Request {
        wire::apply(
            &self.review_id,
            &self.review_digest,
            request_key,
            self.selections.as_ref(),
        )
    }
}

/// A review an opening received, checked, with the scripts and comparisons
/// the person has opened in it.
#[derive(Clone, Debug)]
pub struct Reviewed {
    opening: Opening,
    review: Review,
    assessment: Assessment,
    marked: Vec<wire::PackageRef>,
    scripts: HashMap<SourceRef, script::Script>,
    comparisons: HashMap<String, compare::Comparing>,
    invalid: Option<Invalid>,
    /// What the person picked in the review's lists, list by list.
    picked: card_picks::Selections,
    /// The flows whose new access the person allowed, by package.
    allowed: BTreeSet<String>,
}

impl Reviewed {
    /// `review`, the answer `answered` brought to `opening`, checked.
    /// The caller can request a summary before opening any file disclosure.
    pub fn new(opening: Opening, answered: &Answered, review: Review) -> Self {
        let assessment = assess(&opening, answered, &review);
        let picked = picks::started(&assessment.picks);
        Self {
            opening,
            review,
            assessment,
            marked: Vec::new(),
            scripts: HashMap::new(),
            comparisons: HashMap::new(),
            invalid: None,
            picked,
            allowed: BTreeSet::new(),
        }
    }

    pub fn opening(&self) -> &Opening {
        &self.opening
    }

    pub fn review(&self) -> &Review {
        &self.review
    }

    pub fn assessment(&self) -> &Assessment {
        &self.assessment
    }

    /// The exact releases a local approval would cover, in verified review order.
    pub fn marked(&self) -> &[wire::PackageRef] {
        &self.marked
    }

    /// Why a read ended the review, once one has.
    pub fn invalid(&self) -> Option<&Invalid> {
        self.invalid.as_ref()
    }

    /// Whether an open disclosure holds approval: its read is out, or got
    /// no answer and can be tried again. Closing it lets go.
    pub fn held(&self) -> bool {
        self.scripts.values().any(script::Script::holds)
            || self.comparisons.values().any(compare::Comparing::holds)
    }

    /// The approval of this review, when it can be approved now: checked
    /// with nothing blocking it, not ended by a read, with no open
    /// disclosure holding it, with enough picked in each of its lists, and
    /// with all new access of its flows allowed.
    pub fn approval(&self) -> Option<Approval> {
        // A local approval cannot use the fleet write path: it needs the
        // verified local computer and service for its request and recovery.
        if self.opening.operation == Operation::ApproveHere {
            return None;
        }
        self.checked_approval()
    }

    fn approval_here(&self) -> Option<Approval> {
        if self.opening.operation != Operation::ApproveHere || self.marked.is_empty() {
            return None;
        }
        self.checked_approval()
    }

    fn checked_approval(&self) -> Option<Approval> {
        let picks = &self.assessment.picks;
        let sections = picks::sections(picks);
        let picked = card_picks::meets(&sections, &self.picked);
        let allowed = (self.assessment.new_access.iter()).all(|one| self.allows(&one.package));
        (self.assessment.blockers.is_empty()
            && self.invalid.is_none()
            && !self.held()
            && picked
            && allowed)
            .then(|| Approval {
                review_id: self.review.review_id.clone(),
                review_digest: self.review.review_digest.clone(),
                selections: (!picks.is_empty())
                    .then(|| card_picks::selections(&sections, &self.picked)),
                route: self.opening.route.clone(),
                opening: self.opening.id,
            })
    }

    /// What the person picked in the review's lists, list by list, in the
    /// order picked.
    pub fn picked(&self) -> &card_picks::Selections {
        &self.picked
    }

    /// The same with every list named, as the approval sends it.
    pub fn selections(&self) -> card_picks::Selections {
        card_picks::selections(&picks::sections(&self.assessment.picks), &self.picked)
    }

    /// Whether the service itself may ask whether it's the person, too, when
    /// the ticks sign: their signatures stand for its own check only while
    /// CortexKit certifies every package that comes in.
    pub fn asks_twice(&self) -> bool {
        self.assessment.packages.iter().any(|line| {
            matches!(
                line.change,
                Some(assess::FleetChange::Added | assess::FleetChange::Updated { .. })
            ) && !line.origin.first_party
        })
    }

    /// Picks or unpicks option `id` of the list `key`, within the list's
    /// counts. Says whether anything changed. Nothing is sent: the picks go
    /// out only with the approval.
    pub fn toggle_pick(&mut self, key: &str, id: &str) -> bool {
        self.invalid.is_none() && picks::toggle(&self.assessment.picks, &mut self.picked, key, id)
    }

    /// Whether the person allowed the new access of the flow `package`.
    pub fn allows(&self, package: &str) -> bool {
        self.allowed.contains(package)
    }

    /// Allows the new access of the flow `package`, or takes that back. It
    /// stands for this review alone: another answer starts with none. Says
    /// whether anything changed.
    pub fn toggle_access(&mut self, package: &str) -> bool {
        let asked = (self.assessment.new_access.iter()).any(|one| one.package == package);
        if self.invalid.is_some() || !asked {
            return false;
        }
        if !self.allowed.remove(package) {
            self.allowed.insert(package.to_owned());
        }
        true
    }

    /// Whether an answer from `answered` belongs to this review's opening
    /// and connection, while the review still stands.
    fn ours(&self, answered: &Answered) -> bool {
        self.invalid.is_none()
            && answered.route == self.opening.route
            && answered.opening == self.opening.id
    }

    fn ask(&self, request: Request) -> Asked {
        Asked {
            ticket: Ticket::next(),
            route: self.opening.route.clone(),
            request,
        }
    }

    /// Ends the review: every disclosure is let go, so no later answer to
    /// one of its reads is taken.
    fn end(&mut self, why: Invalid) {
        self.invalid = Some(why);
        self.scripts.clear();
        self.comparisons.clear();
    }

    /// The script `source_ref` names, by its declaration.
    fn declared(&self, source_ref: &SourceRef) -> Option<&Declared> {
        self.assessment
            .cards()
            .filter_map(|card| card.script.as_ref())
            .find(|declared| &declared.source_ref == source_ref)
    }

    /// Opens the disclosure of the script `source_ref` names: the first read
    /// of it, or none when its read is already out, it was read already, or
    /// no flow of this review owns it as declared.
    pub fn open_script(&mut self, source_ref: &SourceRef) -> Option<Asked> {
        if self.invalid.is_some() {
            return None;
        }
        let declared = self.declared(source_ref)?.clone();
        if let Some(open) = self.scripts.get_mut(source_ref) {
            open.open = true;
            return None;
        }
        let ticket = Ticket::next();
        match script::Script::start(declared, ticket) {
            Ok((opened, offset)) => {
                self.scripts.insert(source_ref.clone(), opened);
                // An empty script has nothing to read and is checked at once.
                offset.map(|offset| Asked {
                    ticket,
                    route: self.opening.route.clone(),
                    request: wire::source(&self.review.review_id, source_ref, offset),
                })
            }
            Err(why) => {
                self.end(why);
                None
            }
        }
    }

    /// Closes the disclosure of `source_ref`. A script read in full is kept
    /// for the review's life; a read still out, or one that got no answer,
    /// is let go, and an answer to it is dropped.
    pub fn close_script(&mut self, source_ref: &SourceRef) {
        if let Some(open) = self.scripts.get_mut(source_ref) {
            if open.read() {
                open.open = false;
            } else {
                self.scripts.remove(source_ref);
            }
        }
    }

    /// Try again, for a script whose read got no answer: the same range is
    /// asked again.
    pub fn retry_script(&mut self, source_ref: &SourceRef) -> Option<Asked> {
        if self.invalid.is_some() {
            return None;
        }
        let ticket = Ticket::next();
        let offset = self.scripts.get_mut(source_ref)?.retry(ticket)?;
        Some(Asked {
            ticket,
            route: self.opening.route.clone(),
            request: wire::source(&self.review.review_id, source_ref, offset),
        })
    }

    /// Takes the answer to the script read `ticket` names, from
    /// `answered`: the next read when more of the script remains. An answer
    /// the review no longer waits for is dropped.
    pub fn script_answered(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Chunk>,
    ) -> Option<Asked> {
        if !self.ours(answered) {
            return None;
        }
        let (source_ref, open) = self
            .scripts
            .iter_mut()
            .find(|(_, open)| open.waits_for(ticket))?;
        let source_ref = source_ref.clone();
        let next = Ticket::next();
        match open.take(reply, next) {
            Ok(Some(offset)) => Some(Asked {
                ticket: next,
                route: self.opening.route.clone(),
                request: wire::source(&self.review.review_id, &source_ref, offset),
            }),
            Ok(None) => None,
            Err(why) => {
                self.end(why);
                None
            }
        }
    }

    /// How the disclosure of `source_ref` stands, with the script's text
    /// once it is read and checked in full.
    pub fn script(&self, source_ref: &SourceRef) -> Disclosure<&str> {
        self.scripts
            .get(source_ref)
            .map_or(Disclosure::Closed, script::Script::shown)
    }

    /// Opens the comparison of the two archives the update moves `package`
    /// between: its read, or none when it is out already, was read already,
    /// or the review claims no such pair of archives.
    pub fn open_comparison(&mut self, package: &str) -> Option<Asked> {
        if self.invalid.is_some() {
            return None;
        }
        let pair = self
            .assessment
            .comparable
            .iter()
            .find(|pair| pair.package == package)?
            .clone();
        if let Some(open) = self.comparisons.get_mut(package) {
            open.open = true;
            return None;
        }
        let asked = self.ask(wire::compare(&self.review.review_id, package));
        self.comparisons.insert(
            package.to_owned(),
            compare::Comparing::start(pair, asked.ticket),
        );
        Some(asked)
    }

    /// Closes the comparison of `package`, as [`Reviewed::close_script`]
    /// closes a script.
    pub fn close_comparison(&mut self, package: &str) {
        if let Some(open) = self.comparisons.get_mut(package) {
            if open.read() {
                open.open = false;
            } else {
                self.comparisons.remove(package);
            }
        }
    }

    /// Try again, for a comparison whose read got no answer.
    pub fn retry_comparison(&mut self, package: &str) -> Option<Asked> {
        if self.invalid.is_some() || !self.comparisons.get(package)?.can_retry() {
            return None;
        }
        let asked = self.ask(wire::compare(&self.review.review_id, package));
        self.comparisons.get_mut(package)?.retry(asked.ticket);
        Some(asked)
    }

    /// Takes the answer to the comparison `ticket` names, from `answered`.
    /// An answer the review no longer waits for is dropped.
    pub fn comparison_answered(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Comparison>,
    ) {
        if !self.ours(answered) {
            return;
        }
        let Some(open) = self
            .comparisons
            .values_mut()
            .find(|open| open.waits_for(ticket))
        else {
            return;
        };
        if let Err(why) = open.take(reply) {
            self.end(why);
        }
    }

    /// How the comparison of `package` stands, with the files it lists once
    /// it is read and checked.
    pub fn comparison(&self, package: &str) -> Disclosure<&Compared> {
        self.comparisons
            .get(package)
            .map_or(Disclosure::Closed, compare::Comparing::shown)
    }
}

#[cfg(test)]
mod tests;
